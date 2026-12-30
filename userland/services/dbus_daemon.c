#include <stdint.h>
#include <stddef.h>

#define AF_UNIX     1
#define SOCK_STREAM 1
#define MAX_NAMES   16

struct sockaddr_un {
    uint16_t sun_family;
    char     sun_path[108];
};

static char g_names[MAX_NAMES][64];
static int g_name_count = 0;

static inline long sc6(long nr, long a0, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a3;
    register long r8  __asm__("r8")  = a4;
    register long r9  __asm__("r9")  = a5;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return ret;
}

static __attribute__((noreturn)) void sys_exit(int code) {
    sc6(231, code, 0, 0, 0, 0, 0);
    __builtin_unreachable();
}

static size_t s_len(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static void s_copy(char *dst, const char *src, size_t cap) {
    size_t i = 0;
    while (src[i] && i + 1 < cap) {
        dst[i] = src[i];
        i++;
    }
    dst[i] = '\0';
}

static int s_starts(const char *s, const char *p) {
    for (size_t i = 0; p[i]; i++) {
        if (s[i] != p[i]) return 0;
    }
    return 1;
}

static int s_eq(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && b[i]) {
        if (a[i] != b[i]) return 0;
        i++;
    }
    return a[i] == b[i];
}

static void append_str(char *dst, size_t *pos, size_t cap, const char *s) {
    for (size_t i = 0; s[i] && *pos + 1 < cap; i++) {
        dst[(*pos)++] = s[i];
    }
    dst[*pos] = '\0';
}

static void fill_sockaddr_un(struct sockaddr_un *sa, const char *path) {
    uint8_t *p = (uint8_t *)sa;
    for (size_t i = 0; i < sizeof(*sa); i++) p[i] = 0;
    sa->sun_family = AF_UNIX;
    for (size_t i = 0; path[i] && i + 1 < sizeof(sa->sun_path); i++) {
        sa->sun_path[i] = path[i];
    }
}

__attribute__((used)) static void dbus_main(void) {
    const char sock_path[] = "/run/dbus/system_bus_socket";
    sc6(87, (long)(uintptr_t)sock_path, 0, 0, 0, 0, 0);

    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, sock_path);

    long sfd = sc6(41, AF_UNIX, SOCK_STREAM, 0, 0, 0, 0);
    if (sfd < 0) sys_exit(1);
    if (sc6(49, sfd, (long)(uintptr_t)&addr, sizeof(addr), 0, 0, 0) != 0) sys_exit(2);
    if (sc6(50, sfd, 8, 0, 0, 0, 0) != 0) sys_exit(3);

    int running = 1;
    while (running) {
        long cfd = sc6(288, sfd, 0, 0, 0, 0, 0);
        if (cfd < 0) continue;

        char buf[256];
        for (;;) {
            size_t len = 0;
            long n = 0;
            while (len + 1 < sizeof(buf)) {
                char ch = 0;
                n = sc6(0, cfd, (long)(uintptr_t)&ch, 1, 0, 0, 0);
                if (n <= 0) break;
                if (ch == '\n') break;
                if (ch != '\r') buf[len++] = ch;
            }
            if (n <= 0 && len == 0) break;
            buf[len] = '\0';
            if (len == 0) continue;

            if (s_starts(buf, "AUTH EXTERNAL")) {
                const char ok[] = "OK 726f6b657464627573\r\n";
                sc6(1, cfd, (long)(uintptr_t)ok, sizeof(ok) - 1, 0, 0, 0);
            } else if (s_eq(buf, "BEGIN")) {
                /* Ready for bus messages */
                continue;
            } else if (s_eq(buf, "HELLO")) {
                sc6(1, cfd, (long)(uintptr_t)":1.1\n", 5, 0, 0, 0);
            } else if (s_starts(buf, "REQUEST_NAME ")) {
                const char *nm = buf + 13;
                if (g_name_count < MAX_NAMES) {
                    s_copy(g_names[g_name_count++], nm, sizeof(g_names[0]));
                }
                sc6(1, cfd, (long)(uintptr_t)"OK\n", 3, 0, 0, 0);
            } else if (s_eq(buf, "LIST_NAMES")) {
                char resp[1024];
                size_t rpos = 0;
                resp[0] = '\0';
                for (int i = 0; i < g_name_count; i++) {
                    append_str(resp, &rpos, sizeof(resp), g_names[i]);
                    append_str(resp, &rpos, sizeof(resp), "\n");
                }
                if (rpos == 0) append_str(resp, &rpos, sizeof(resp), "\n");
                sc6(1, cfd, (long)(uintptr_t)resp, (long)s_len(resp), 0, 0, 0);
            } else if (s_eq(buf, "SHUTDOWN")) {
                sc6(1, cfd, (long)(uintptr_t)"BYE\n", 4, 0, 0, 0);
                running = 0;
                break;
            } else {
                sc6(1, cfd, (long)(uintptr_t)"ERR\n", 4, 0, 0, 0);
            }
        }
        sc6(3, cfd, 0, 0, 0, 0, 0);
    }

    sc6(3, sfd, 0, 0, 0, 0, 0);
    sc6(87, (long)(uintptr_t)sock_path, 0, 0, 0, 0, 0);
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call dbus_main\n"
);
