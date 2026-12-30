#include <stdint.h>
#include <stddef.h>

#define AF_UNIX      1
#define SOCK_STREAM  1
#define O_RDONLY     0
#define O_DIRECTORY  0x10000
#define MAX_UNITS    16

struct sockaddr_un {
    uint16_t sun_family;
    char     sun_path[108];
};

struct unit {
    char name[48];
    char desc[64];
    char exec[96];
    char state[16];
    int32_t pid;
};

static struct unit g_units[MAX_UNITS];
static int g_unit_count = 0;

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

static int s_eq(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && b[i]) {
        if (a[i] != b[i]) return 0;
        i++;
    }
    return a[i] == b[i];
}

static int s_starts(const char *s, const char *p) {
    for (size_t i = 0; p[i]; i++) {
        if (s[i] != p[i]) return 0;
    }
    return 1;
}

static int s_ends(const char *s, const char *suf) {
    size_t ls = s_len(s);
    size_t lq = s_len(suf);
    if (ls < lq) return 0;
    for (size_t i = 0; i < lq; i++) {
        if (s[ls - lq + i] != suf[i]) return 0;
    }
    return 1;
}

static void append_str(char *dst, size_t *pos, size_t cap, const char *s) {
    for (size_t i = 0; s[i] && *pos + 1 < cap; i++) {
        dst[(*pos)++] = s[i];
    }
    dst[*pos] = '\0';
}

static void append_i32(char *dst, size_t *pos, size_t cap, int32_t v) {
    char tmp[16];
    int n = 0;
    if (v <= 0) {
        append_str(dst, pos, cap, "0");
        return;
    }
    while (v > 0 && n < 16) {
        tmp[n++] = (char)('0' + (v % 10));
        v /= 10;
    }
    while (n > 0 && *pos + 1 < cap) {
        dst[(*pos)++] = tmp[--n];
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

static void parse_service_file(const char *name) {
    if (g_unit_count >= MAX_UNITS) return;
    char full[128];
    size_t p = 0;
    append_str(full, &p, sizeof(full), "/etc/systemd/system/");
    append_str(full, &p, sizeof(full), name);

    long fd = sc6(257, -100, (long)(uintptr_t)full, O_RDONLY, 0, 0, 0);
    if (fd < 0) return;

    char buf[512];
    long n = sc3(0, fd, (long)(uintptr_t)buf, sizeof(buf) - 1);
    sc3(3, fd, 0, 0);
    if (n <= 0) return;
    buf[n] = '\0';

    struct unit *u = &g_units[g_unit_count++];
    s_copy(u->name, name, sizeof(u->name));
    s_copy(u->desc, name, sizeof(u->desc));
    u->exec[0] = '\0';
    s_copy(u->state, "inactive", sizeof(u->state));
    u->pid = 0;

    size_t i = 0;
    while (buf[i]) {
        char line[128];
        size_t l = 0;
        while (buf[i] && buf[i] != '\n' && buf[i] != '\r' && l + 1 < sizeof(line)) {
            line[l++] = buf[i++];
        }
        line[l] = '\0';
        while (buf[i] == '\n' || buf[i] == '\r') i++;

        if (s_starts(line, "Description=")) {
            s_copy(u->desc, line + 12, sizeof(u->desc));
        } else if (s_starts(line, "ExecStart=")) {
            s_copy(u->exec, line + 10, sizeof(u->exec));
        }
    }
}

static void scan_units(void) {
    long dfd = sc6(257, -100, (long)(uintptr_t)"/etc/systemd/system", O_RDONLY | O_DIRECTORY, 0, 0, 0);
    if (dfd < 0) return;

    uint8_t dbuf[1024];
    for (;;) {
        long n = sc3(217, dfd, (long)(uintptr_t)dbuf, sizeof(dbuf));
        if (n <= 0) break;
        long off = 0;
        while (off < n) {
            uint16_t reclen = *(uint16_t *)(dbuf + off + 16);
            if (reclen < 20 || off + reclen > n) break;
            const char *name = (const char *)(dbuf + off + 19);
            if (s_ends(name, ".service")) {
                parse_service_file(name);
            }
            off += reclen;
        }
    }
    sc3(3, dfd, 0, 0);
}

static struct unit *find_unit(const char *name) {
    for (int i = 0; i < g_unit_count; i++) {
        if (s_eq(g_units[i].name, name)) return &g_units[i];
    }
    return NULL;
}

static void exec_unit(struct unit *u) {
    if (u->exec[0] == '\0') {
        s_copy(u->state, "active", sizeof(u->state));
        u->pid = 0;
        return;
    }
    char cmd_copy[96];
    s_copy(cmd_copy, u->exec, sizeof(cmd_copy));
    char *argv[8];
    int argc = 0;
    size_t i = 0;
    while (cmd_copy[i] && argc < 7) {
        while (cmd_copy[i] == ' ' || cmd_copy[i] == '\t') i++;
        if (!cmd_copy[i]) break;
        argv[argc++] = &cmd_copy[i];
        while (cmd_copy[i] && cmd_copy[i] != ' ' && cmd_copy[i] != '\t') i++;
        if (cmd_copy[i]) cmd_copy[i++] = '\0';
    }
    argv[argc] = NULL;
    if (argc == 0) return;

    long pid = sc3(57, 0, 0, 0);
    if (pid == 0) {
        char *envp[2] = { "PATH=/bin:/c/Windows/System32", NULL };
        sc3(59, (long)(uintptr_t)argv[0], (long)(uintptr_t)argv, (long)(uintptr_t)envp);
        sys_exit(127);
    } else if (pid > 0) {
        u->pid = (int32_t)pid;
        s_copy(u->state, "active", sizeof(u->state));
        int32_t wstatus = 0;
        (void)sc6(61, pid, (long)(uintptr_t)&wstatus, 0, 0, 0, 0);
    }
}

__attribute__((used)) static void systemd_main(void) {
    scan_units();

    const char sock_path[] = "/tmp/systemd.sock";
    sc3(87, (long)(uintptr_t)sock_path, 0, 0); /* unlink stale socket */

    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, sock_path);

    long sfd = sc3(41, AF_UNIX, SOCK_STREAM, 0);
    if (sfd < 0) sys_exit(1);
    if (sc3(49, sfd, (long)(uintptr_t)&addr, sizeof(addr)) != 0) sys_exit(2);
    if (sc3(50, sfd, 8, 0) != 0) sys_exit(3);

    int running = 1;
    while (running) {
        long cfd = sc6(288, sfd, 0, 0, 0, 0, 0);
        if (cfd < 0) continue;

        char req[128];
        long n = sc3(0, cfd, (long)(uintptr_t)req, sizeof(req) - 1);
        if (n <= 0) {
            sc3(3, cfd, 0, 0);
            continue;
        }
        req[n] = '\0';
        while (n > 0 && (req[n - 1] == '\n' || req[n - 1] == '\r')) {
            req[--n] = '\0';
        }

        char resp[1024];
        size_t rpos = 0;
        resp[0] = '\0';

        if (s_eq(req, "LIST")) {
            for (int i = 0; i < g_unit_count; i++) {
                append_str(resp, &rpos, sizeof(resp), g_units[i].name);
                append_str(resp, &rpos, sizeof(resp), " ");
                append_str(resp, &rpos, sizeof(resp), g_units[i].state);
                append_str(resp, &rpos, sizeof(resp), " ");
                append_str(resp, &rpos, sizeof(resp), g_units[i].desc);
                append_str(resp, &rpos, sizeof(resp), "\n");
            }
        } else if (s_starts(req, "STATUS ")) {
            struct unit *u = find_unit(req + 7);
            if (!u) {
                append_str(resp, &rpos, sizeof(resp), "not-found\n");
            } else {
                append_str(resp, &rpos, sizeof(resp), u->name);
                append_str(resp, &rpos, sizeof(resp), " ");
                append_str(resp, &rpos, sizeof(resp), u->state);
                append_str(resp, &rpos, sizeof(resp), " pid=");
                append_i32(resp, &rpos, sizeof(resp), u->pid);
                append_str(resp, &rpos, sizeof(resp), " exec=");
                append_str(resp, &rpos, sizeof(resp), u->exec);
                append_str(resp, &rpos, sizeof(resp), " desc=");
                append_str(resp, &rpos, sizeof(resp), u->desc);
                append_str(resp, &rpos, sizeof(resp), "\n");
            }
        } else if (s_starts(req, "START ")) {
            struct unit *u = find_unit(req + 6);
            if (!u) {
                append_str(resp, &rpos, sizeof(resp), "not-found\n");
            } else {
                exec_unit(u);
                append_str(resp, &rpos, sizeof(resp), u->name);
                append_str(resp, &rpos, sizeof(resp), " ");
                append_str(resp, &rpos, sizeof(resp), u->state);
                append_str(resp, &rpos, sizeof(resp), " pid=");
                append_i32(resp, &rpos, sizeof(resp), u->pid);
                append_str(resp, &rpos, sizeof(resp), "\n");
            }
        } else if (s_starts(req, "STOP ")) {
            struct unit *u = find_unit(req + 5);
            if (!u) {
                append_str(resp, &rpos, sizeof(resp), "not-found\n");
            } else {
                s_copy(u->state, "stopped", sizeof(u->state));
                u->pid = 0;
                append_str(resp, &rpos, sizeof(resp), u->name);
                append_str(resp, &rpos, sizeof(resp), " stopped\n");
            }
        } else if (s_eq(req, "SHUTDOWN")) {
            append_str(resp, &rpos, sizeof(resp), "shutting-down\n");
            running = 0;
        } else {
            append_str(resp, &rpos, sizeof(resp), "unknown-command\n");
        }

        if (rpos > 0) sc3(1, cfd, (long)(uintptr_t)resp, (long)rpos);
        sc3(3, cfd, 0, 0);
    }

    sc3(3, sfd, 0, 0);
    sc3(87, (long)(uintptr_t)sock_path, 0, 0);
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call systemd_main\n"
);
