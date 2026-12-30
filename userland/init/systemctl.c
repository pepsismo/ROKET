#include <stdint.h>
#include <stddef.h>

#define AF_UNIX     1
#define SOCK_STREAM 1

struct sockaddr_un {
    uint16_t sun_family;
    char     sun_path[108];
};

struct timespec {
    int64_t tv_sec;
    int64_t tv_nsec;
};

static inline long sc3(long nr, long a0, long a1, long a2) {
    long ret;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2) : "rcx", "r11", "memory");
    return ret;
}

static __attribute__((noreturn)) void sys_exit(int code) {
    sc3(231, code, 0, 0);
    __builtin_unreachable();
}

static size_t s_len(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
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

static void puts_raw(const char *s) {
    sc3(1, 1, (long)(uintptr_t)s, (long)s_len(s));
}

static void fill_sockaddr_un(struct sockaddr_un *sa, const char *path) {
    uint8_t *p = (uint8_t *)sa;
    for (size_t i = 0; i < sizeof(*sa); i++) p[i] = 0;
    sa->sun_family = AF_UNIX;
    for (size_t i = 0; path[i] && i + 1 < sizeof(sa->sun_path); i++) {
        sa->sun_path[i] = path[i];
    }
}

__attribute__((used)) static void systemctl_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    const char **argv = (const char **)(sp + 1);
    if (argc < 2) {
        puts_raw("usage: systemctl <list-units|status|start|stop|shutdown> [unit]\n");
        sys_exit(2);
    }

    char cmd[128];
    size_t cpos = 0;
    cmd[0] = '\0';

    if (s_eq(argv[1], "list-units")) {
        append_str(cmd, &cpos, sizeof(cmd), "LIST\n");
    } else if (s_eq(argv[1], "status") && argc >= 3) {
        append_str(cmd, &cpos, sizeof(cmd), "STATUS ");
        append_str(cmd, &cpos, sizeof(cmd), argv[2]);
        append_str(cmd, &cpos, sizeof(cmd), "\n");
    } else if (s_eq(argv[1], "start") && argc >= 3) {
        append_str(cmd, &cpos, sizeof(cmd), "START ");
        append_str(cmd, &cpos, sizeof(cmd), argv[2]);
        append_str(cmd, &cpos, sizeof(cmd), "\n");
    } else if (s_eq(argv[1], "stop") && argc >= 3) {
        append_str(cmd, &cpos, sizeof(cmd), "STOP ");
        append_str(cmd, &cpos, sizeof(cmd), argv[2]);
        append_str(cmd, &cpos, sizeof(cmd), "\n");
    } else if (s_eq(argv[1], "shutdown")) {
        append_str(cmd, &cpos, sizeof(cmd), "SHUTDOWN\n");
    } else {
        puts_raw("usage: systemctl <list-units|status|start|stop|shutdown> [unit]\n");
        sys_exit(2);
    }

    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, "/tmp/systemd.sock");

    long cfd = -1;
    for (int attempt = 0; attempt < 20; attempt++) {
        cfd = sc3(41, AF_UNIX, SOCK_STREAM, 0);
        if (cfd < 0) sys_exit(1);
        if (sc3(42, cfd, (long)(uintptr_t)&addr, sizeof(addr)) == 0) {
            break;
        }
        sc3(3, cfd, 0, 0);
        cfd = -1;
        struct timespec ts = { 0, 5000000 }; /* 5 ms */
        sc3(35, (long)(uintptr_t)&ts, 0, 0);
    }
    if (cfd < 0) {
        puts_raw("systemctl: failed to connect to /tmp/systemd.sock\n");
        sys_exit(1);
    }

    sc3(1, cfd, (long)(uintptr_t)cmd, (long)cpos);
    char resp[1024];
    long n = sc3(0, cfd, (long)(uintptr_t)resp, sizeof(resp) - 1);
    sc3(3, cfd, 0, 0);
    if (n > 0) {
        resp[n] = '\0';
        puts_raw(resp);
    }
    sys_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call systemctl_main\n\t"
        "ud2\n\t"
    );
}
