#include <stdint.h>
#include <stddef.h>

#define O_RDWR     2
#define POLLIN     0x0001
#define TCSETS     0x5402ul
#define TIOCGWINSZ 0x5413ul
#define TIOCSWINSZ 0x5414ul
#define TIOCGPTN   0x80045430ul
#define TIOCSPTLCK 0x40045431ul

struct winsize {
    uint16_t ws_row;
    uint16_t ws_col;
    uint16_t ws_xpixel;
    uint16_t ws_ypixel;
};

struct pollfd {
    int32_t fd;
    int16_t events;
    int16_t revents;
};

static inline long sc3(long nr, long a0, long a1, long a2) {
    long ret;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2) : "rcx", "r11", "memory");
    return ret;
}

static inline long sc6(long nr, long a0, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a3;
    register long r8  __asm__("r8")  = a4;
    register long r9  __asm__("r9")  = a5;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return ret;
}

static __attribute__((noreturn)) void sys_exit(int code) {
    sc3(231, code, 0, 0);
    __builtin_unreachable();
}

static int s_eq_n(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        if (a[i] != b[i]) return 0;
    }
    return 1;
}

static void puts_raw(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    sc3(1, 1, (long)(uintptr_t)s, (long)n);
}

static void make_pts_path(uint32_t id, char out[32]) {
    const char pfx[] = "/dev/pts/";
    size_t p = 0;
    for (size_t i = 0; pfx[i]; i++) out[p++] = pfx[i];
    char tmp[16];
    size_t k = 0;
    if (id == 0) {
        tmp[k++] = '0';
    } else {
        while (id > 0) {
            tmp[k++] = (char)('0' + (id % 10));
            id /= 10;
        }
    }
    for (size_t i = 0; i < k; i++) out[p++] = tmp[k - 1 - i];
    out[p] = '\0';
}

__attribute__((used)) static void pty_main(void) {
    long fd_m = sc6(257, -100, (long)(uintptr_t)"/dev/ptmx", O_RDWR, 0, 0, 0);
    if (fd_m < 0) sys_exit(1);

    uint32_t pty_id = 0xFFFFFFFFu;
    if (sc3(16, fd_m, (long)TIOCGPTN, (long)(uintptr_t)&pty_id) != 0) sys_exit(2);

    char pts_path[32];
    make_pts_path(pty_id, pts_path);

    /* Slave must reject open while locked. */
    long locked_open = sc6(257, -100, (long)(uintptr_t)pts_path, O_RDWR, 0, 0, 0);
    if (locked_open >= 0) sys_exit(3);

    int32_t unlock = 0;
    if (sc3(16, fd_m, (long)TIOCSPTLCK, (long)(uintptr_t)&unlock) != 0) sys_exit(4);

    long fd_s = sc6(257, -100, (long)(uintptr_t)pts_path, O_RDWR, 0, 0, 0);
    if (fd_s < 0) sys_exit(5);

    struct winsize ws_set = { 40, 100, 0, 0 };
    if (sc3(16, fd_m, (long)TIOCSWINSZ, (long)(uintptr_t)&ws_set) != 0) sys_exit(6);
    struct winsize ws_get = { 0, 0, 0, 0 };
    if (sc3(16, fd_s, (long)TIOCGWINSZ, (long)(uintptr_t)&ws_get) != 0) sys_exit(7);
    if (ws_get.ws_row != 40 || ws_get.ws_col != 100) sys_exit(8);

    /* Cooked mode: backspace deletes 'c' before newline commits line. */
    const char cooked_in[] = "abc\x7f" "d\n";
    if (sc3(1, fd_m, (long)(uintptr_t)cooked_in, sizeof(cooked_in) - 1) != (long)(sizeof(cooked_in) - 1)) {
        sys_exit(9);
    }
    struct pollfd pfd = { (int32_t)fd_s, POLLIN, 0 };
    if (sc3(7, (long)(uintptr_t)&pfd, 1, 100) != 1 || (pfd.revents & POLLIN) == 0) sys_exit(10);

    char buf[64];
    long r = sc3(0, fd_s, (long)(uintptr_t)buf, sizeof(buf));
    if (r != 4 || !s_eq_n(buf, "abd\n", 4)) sys_exit(11);

    /* Drain echo from master so the child test starts clean. */
    struct pollfd mpfd = { (int32_t)fd_m, POLLIN, 0 };
    while (sc3(7, (long)(uintptr_t)&mpfd, 1, 0) > 0 && (mpfd.revents & POLLIN)) {
        if (sc3(0, fd_m, (long)(uintptr_t)buf, sizeof(buf)) <= 0) break;
    }

    /* Raw mode: immediate delivery without newline. */
    uint8_t raw_tio[36];
    for (int i = 0; i < 36; i++) raw_tio[i] = 0;
    if (sc3(16, fd_s, (long)TCSETS, (long)(uintptr_t)raw_tio) != 0) sys_exit(12);
    if (sc3(1, fd_m, (long)(uintptr_t)"XY", 2) != 2) sys_exit(13);
    r = sc3(0, fd_s, (long)(uintptr_t)buf, sizeof(buf));
    if (r != 2 || buf[0] != 'X' || buf[1] != 'Y') sys_exit(14);

    /* Child process attached to PTY slave. */
    long pid = sc3(57, 0, 0, 0);
    if (pid < 0) sys_exit(15);
    if (pid == 0) {
        sc3(33, fd_s, 0, 0);
        sc3(33, fd_s, 1, 0);
        sc3(33, fd_s, 2, 0);
        sc3(3, fd_m, 0, 0);
        sc3(3, fd_s, 0, 0);
        const char msg[] = "pty-child-ok\n";
        sc3(1, 1, (long)(uintptr_t)msg, sizeof(msg) - 1);
        sys_exit(0);
    }

    sc3(3, fd_s, 0, 0);
    mpfd.revents = 0;
    if (sc3(7, (long)(uintptr_t)&mpfd, 1, 500) != 1 || (mpfd.revents & POLLIN) == 0) sys_exit(16);
    r = sc3(0, fd_m, (long)(uintptr_t)buf, sizeof(buf));
    if (r < 13 || !s_eq_n(buf, "pty-child-ok\n", 13)) sys_exit(17);

    int32_t wstatus = -1;
    if (sc6(61, pid, (long)(uintptr_t)&wstatus, 0, 0, 0, 0) != pid) sys_exit(18);
    if (((wstatus >> 8) & 0xFF) != 0) sys_exit(19);
    sc3(3, fd_m, 0, 0);

    puts_raw("[TEST:linux-pty] PASS (ptmx+pts+TIOCGPTN+TIOCSPTLCK+TIOCSWINSZ+cooked+raw+poll+child-tty)\n");
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call pty_main\n"
);
