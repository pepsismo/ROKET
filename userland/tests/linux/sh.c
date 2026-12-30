#include <stdint.h>
#include <stddef.h>

static inline long syscall3(long nr, long a0, long a1, long a2) {
    long ret;
    __asm__ volatile (
        "syscall"
        : "=a"(ret)
        : "a"(nr), "D"(a0), "S"(a1), "d"(a2)
        : "rcx", "r11", "memory"
    );
    return ret;
}

static inline long syscall6(long nr, long a0, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a3;
    register long r8  __asm__("r8")  = a4;
    register long r9  __asm__("r9")  = a5;
    __asm__ volatile (
        "syscall"
        : "=a"(ret)
        : "a"(nr), "D"(a0), "S"(a1), "d"(a2), "r"(r10), "r"(r8), "r"(r9)
        : "rcx", "r11", "memory"
    );
    return ret;
}

static __attribute__((noreturn)) void sys_exit(int code) {
    syscall3(231, code, 0, 0);
    __builtin_unreachable();
}

static size_t s_len(const char *s) {
    size_t n = 0;
    while (s[n] != '\0') n++;
    return n;
}

static char to_lower(char c) {
    if (c >= 'A' && c <= 'Z') return (char)(c - 'A' + 'a');
    return c;
}

static int s_eq(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && b[i]) {
        if (a[i] != b[i]) return 0;
        i++;
    }
    return a[i] == b[i];
}

static int s_ieq(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && b[i]) {
        if (to_lower(a[i]) != to_lower(b[i])) return 0;
        i++;
    }
    return a[i] == b[i];
}

static void puts_raw(const char *s) {
    syscall3(1, 1, (long)(uintptr_t)s, (long)s_len(s));
}

static void normalize_path(const char *in, char *out, size_t cap) {
    size_t j = 0;
    for (size_t i = 0; in[i] && j + 1 < cap; i++) {
        char c = in[i];
        if (c == '\\') c = '/';
        out[j++] = c;
    }
    out[j] = '\0';
}

static int cmd_cd(const char *raw_path) {
    char path[128];
    normalize_path(raw_path, path, sizeof(path));
    long rc = syscall3(80, (long)(uintptr_t)path, 0, 0);
    if (rc < 0) {
        puts_raw("cd: no such directory: ");
        puts_raw(path);
        puts_raw("\n");
        return -1;
    }
    return 0;
}

static int cmd_uname(void) {
    char uts[390];
    if (syscall3(63, (long)(uintptr_t)uts, 0, 0) != 0) return -1;
    puts_raw(uts);
    puts_raw(" ");
    puts_raw(uts + 65);
    puts_raw(" ");
    puts_raw(uts + 130);
    puts_raw(" ");
    puts_raw(uts + 260);
    puts_raw("\n");
    return 0;
}

static int cmd_pwd(void) {
    char buf[64];
    if (syscall3(79, (long)(uintptr_t)buf, sizeof(buf), 0) < 2) return -1;
    puts_raw(buf);
    puts_raw("\n");
    return 0;
}

static int cmd_ls(const char *raw_path, int win_style) {
    char path[128];
    normalize_path(raw_path, path, sizeof(path));
    long fd = syscall6(257, -100, (long)(uintptr_t)path, 0x10000, 0, 0, 0);
    if (fd < 0) {
        puts_raw(win_style ? "File Not Found\n" : "ls: cannot open directory\n");
        return -1;
    }
    if (win_style) {
        puts_raw(" Directory of ");
        puts_raw(path);
        puts_raw("\n\n");
    }
    uint8_t buf[512];
    int count = 0;
    for (;;) {
        long n = syscall3(217, fd, (long)(uintptr_t)buf, sizeof(buf));
        if (n <= 0) break;
        long pos = 0;
        while (pos + 19 < n) {
            uint16_t reclen = *(uint16_t *)(buf + pos + 16);
            uint8_t dtype = buf[pos + 18];
            const char *name = (const char *)(buf + pos + 19);
            if (reclen < 20) break;
            if (win_style) {
                puts_raw(dtype == 4 ? "  <DIR>          " : "                 ");
                puts_raw(name);
                puts_raw("\n");
            } else {
                puts_raw("  ");
                puts_raw(name);
                if (dtype == 4) puts_raw("/");
                puts_raw("\n");
            }
            count++;
            pos += reclen;
        }
    }
    syscall3(3, fd, 0, 0);
    return count >= 0 ? 0 : -1;
}

static int cmd_cat(const char *raw_path) {
    long fd = 0;
    char path[128];
    if (raw_path != NULL && raw_path[0] != '\0' && !s_eq(raw_path, "-")) {
        normalize_path(raw_path, path, sizeof(path));
        fd = syscall6(257, -100, (long)(uintptr_t)path, 0, 0, 0, 0);
        if (fd < 0) {
            puts_raw("cat: file not found: ");
            puts_raw(path);
            puts_raw("\n");
            return -1;
        }
    }
    char buf[256];
    for (;;) {
        long n = syscall3(0, fd, (long)(uintptr_t)buf, sizeof(buf));
        if (n <= 0) break;
        syscall3(1, 1, (long)(uintptr_t)buf, n);
    }
    if (fd > 0) {
        syscall3(3, fd, 0, 0);
    }
    return 0;
}

static int cmd_touch(const char *raw_path) {
    char path[128];
    normalize_path(raw_path, path, sizeof(path));
    // O_WRONLY | O_CREAT = 1 | 0x40
    long fd = syscall6(257, -100, (long)(uintptr_t)path, 0x41, 0644, 0, 0);
    if (fd < 0) {
        puts_raw("touch: failed to create ");
        puts_raw(path);
        puts_raw(" (use 8.3 name)\n");
        return -1;
    }
    syscall3(3, fd, 0, 0);
    return 0;
}

static int cmd_mkdir(const char *raw_path) {
    char path[128];
    normalize_path(raw_path, path, sizeof(path));
    long rc = syscall3(258, -100, (long)(uintptr_t)path, 0755);
    if (rc < 0) {
        puts_raw("mkdir: failed for ");
        puts_raw(path);
        puts_raw("\n");
        return -1;
    }
    return 0;
}

static void put_uint(unsigned long v) {
    char tmp[24];
    int n = 0;
    if (v == 0) tmp[n++] = '0';
    while (v > 0 && n < 23) {
        tmp[n++] = (char)('0' + (v % 10));
        v /= 10;
    }
    char out[24];
    int j = 0;
    while (n > 0) out[j++] = tmp[--n];
    out[j] = '\0';
    puts_raw(out);
}

static void put_ip(const uint8_t *ip) {
    for (int i = 0; i < 4; i++) {
        if (i) puts_raw(".");
        put_uint(ip[i]);
    }
}

static int parse_ip(const char *s, uint8_t *out) {
    for (int i = 0; i < 4; i++) {
        if (*s < '0' || *s > '9') return -1;
        unsigned v = 0;
        while (*s >= '0' && *s <= '9') {
            v = v * 10 + (unsigned)(*s - '0');
            if (v > 255) return -1;
            s++;
        }
        out[i] = (uint8_t)v;
        if (i < 3) {
            if (*s != '.') return -1;
            s++;
        }
    }
    return *s == '\0' ? 0 : -1;
}

static void make_sockaddr(uint8_t *sa, const uint8_t *ip, uint16_t port) {
    for (int i = 0; i < 16; i++) sa[i] = 0;
    sa[0] = 2; // AF_INET (little-endian u16)
    sa[2] = (uint8_t)(port >> 8);
    sa[3] = (uint8_t)(port & 0xFF);
    for (int i = 0; i < 4; i++) sa[4 + i] = ip[i];
}

static int cmd_ping(const char *host) {
    uint8_t ip[4];
    if (parse_ip(host, ip) != 0) {
        puts_raw("ping: usage: ping <a.b.c.d>\n");
        return -1;
    }
    // socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP)
    long fd = syscall3(41, 2, 2, 1);
    if (fd < 0) {
        puts_raw("ping: no network (socket failed)\n");
        return -1;
    }
    uint8_t sa[16];
    make_sockaddr(sa, ip, 0);
    puts_raw("PING ");
    put_ip(ip);
    puts_raw("\n");
    int replies = 0;
    for (int seq = 1; seq <= 3; seq++) {
        uint8_t pkt[24];
        for (int i = 0; i < 24; i++) pkt[i] = (uint8_t)('a' + (i % 16));
        pkt[0] = 8; // echo request
        pkt[1] = 0;
        pkt[2] = 0;
        pkt[3] = 0;
        pkt[4] = 0;
        pkt[5] = 0;
        pkt[6] = (uint8_t)(seq >> 8);
        pkt[7] = (uint8_t)(seq & 0xFF);
        if (syscall6(44, fd, (long)(uintptr_t)pkt, sizeof(pkt), 0, (long)(uintptr_t)sa, 16) < 0) {
            puts_raw("ping: sendto failed\n");
            break;
        }
        uint8_t rx[64];
        uint8_t from[16];
        uint32_t alen = 16;
        long n = syscall6(45, fd, (long)(uintptr_t)rx, sizeof(rx), 0, (long)(uintptr_t)from, (long)(uintptr_t)&alen);
        if (n >= 8 && rx[0] == 0) {
            puts_raw("Reply from ");
            put_ip(from + 4);
            puts_raw(": icmp_seq=");
            put_uint((unsigned long)((rx[6] << 8) | rx[7]));
            puts_raw(" bytes=");
            put_uint((unsigned long)n);
            puts_raw("\n");
            replies++;
        } else {
            puts_raw("Request timeout for icmp_seq ");
            put_uint((unsigned long)seq);
            puts_raw("\n");
        }
    }
    syscall3(3, fd, 0, 0);
    put_uint((unsigned long)replies);
    puts_raw("/3 replies\n");
    return replies > 0 ? 0 : -1;
}

static int cmd_http(const char *host, const char *path_arg) {
    uint8_t ip[4];
    if (parse_ip(host, ip) != 0) {
        puts_raw("http: usage: http <a.b.c.d> [path]\n");
        return -1;
    }
    const char *path = (path_arg && path_arg[0]) ? path_arg : "/";
    // socket(AF_INET=2, SOCK_STREAM=1, IPPROTO_TCP=6)
    long fd = syscall3(41, 2, 1, 6);
    if (fd < 0) {
        puts_raw("http: socket failed\n");
        return -1;
    }
    uint8_t sa[16];
    make_sockaddr(sa, ip, 80);
    if (syscall3(42, fd, (long)(uintptr_t)sa, 16) != 0) {
        puts_raw("http: connect failed\n");
        syscall3(3, fd, 0, 0);
        return -1;
    }
    syscall3(1, fd, (long)(uintptr_t)"GET ", 4);
    syscall3(1, fd, (long)(uintptr_t)path, (long)s_len(path));
    syscall3(1, fd, (long)(uintptr_t)" HTTP/1.0\r\nHost: ", 17);
    syscall3(1, fd, (long)(uintptr_t)host, (long)s_len(host));
    syscall3(1, fd, (long)(uintptr_t)"\r\n\r\n", 4);

    char buf[256];
    long total = 0;
    for (int iter = 0; iter < 16; iter++) {
        long n = syscall3(0, fd, (long)(uintptr_t)buf, sizeof(buf));
        if (n <= 0) break;
        syscall3(1, 1, (long)(uintptr_t)buf, n);
        total += n;
    }
    syscall3(3, fd, 0, 0);
    return total > 0 ? 0 : -1;
}

static int cmd_nslookup(const char *name, const char *server) {
    uint8_t srv[4] = {10, 0, 2, 3};
    if (server && parse_ip(server, srv) != 0) {
        puts_raw("nslookup: bad server address\n");
        return -1;
    }
    uint8_t q[128];
    size_t n = 0;
    q[n++] = 0x52; q[n++] = 0x4B; // id
    q[n++] = 0x01; q[n++] = 0x00; // RD
    q[n++] = 0x00; q[n++] = 0x01; // QDCOUNT
    for (int i = 0; i < 6; i++) q[n++] = 0;
    size_t label_pos = n++;
    uint8_t label_len = 0;
    for (size_t i = 0; name[i]; i++) {
        if (n + 8 >= sizeof(q)) return -1;
        if (name[i] == '.') {
            q[label_pos] = label_len;
            label_pos = n++;
            label_len = 0;
        } else {
            q[n++] = (uint8_t)name[i];
            label_len++;
        }
    }
    q[label_pos] = label_len;
    q[n++] = 0;
    q[n++] = 0; q[n++] = 1; // QTYPE A
    q[n++] = 0; q[n++] = 1; // QCLASS IN

    long fd = syscall3(41, 2, 2, 0); // UDP
    if (fd < 0) {
        puts_raw("nslookup: no network\n");
        return -1;
    }
    uint8_t sa[16];
    make_sockaddr(sa, srv, 53);
    if (syscall6(44, fd, (long)(uintptr_t)q, (long)n, 0, (long)(uintptr_t)sa, 16) < 0) {
        puts_raw("nslookup: sendto failed\n");
        syscall3(3, fd, 0, 0);
        return -1;
    }
    uint8_t r[512];
    long rn = syscall6(45, fd, (long)(uintptr_t)r, sizeof(r), 0, 0, 0);
    syscall3(3, fd, 0, 0);
    if (rn < 12) {
        puts_raw("nslookup: timeout (no resolver reply)\n");
        return -1;
    }
    unsigned rcode = r[3] & 0x0F;
    unsigned ancount = (unsigned)((r[6] << 8) | r[7]);
    puts_raw("Server: ");
    put_ip(srv);
    puts_raw("\nName:   ");
    puts_raw(name);
    puts_raw("\n");
    if (rcode != 0 || ancount == 0) {
        puts_raw("** no address (rcode=");
        put_uint(rcode);
        puts_raw(")\n");
        return -1;
    }
    // Skip question section.
    size_t p = 12;
    while (p < (size_t)rn && r[p] != 0) p += (size_t)r[p] + 1;
    p += 5;
    for (unsigned a = 0; a < ancount && p + 12 <= (size_t)rn; a++) {
        // Name: pointer (2 bytes) or labels.
        if ((r[p] & 0xC0) == 0xC0) p += 2;
        else { while (p < (size_t)rn && r[p] != 0) p += (size_t)r[p] + 1; p++; }
        if (p + 10 > (size_t)rn) break;
        unsigned type = (unsigned)((r[p] << 8) | r[p + 1]);
        unsigned rdlen = (unsigned)((r[p + 8] << 8) | r[p + 9]);
        p += 10;
        if (type == 1 && rdlen == 4 && p + 4 <= (size_t)rn) {
            puts_raw("Address: ");
            put_ip(r + p);
            puts_raw("\n");
            return 0;
        }
        p += rdlen;
    }
    puts_raw("** no A record\n");
    return -1;
}

static int cmd_rm(const char *raw_path, int is_dir) {
    char path[128];
    normalize_path(raw_path, path, sizeof(path));
    long flags = is_dir ? 0x200 : 0; // AT_REMOVEDIR = 0x200
    long rc = syscall3(263, -100, (long)(uintptr_t)path, flags);
    if (rc < 0) {
        puts_raw(is_dir ? "rmdir: failed for " : "rm: failed for ");
        puts_raw(path);
        puts_raw("\n");
        return -1;
    }
    return 0;
}

static int cmd_cp(const char *raw_src, const char *raw_dst) {
    char src[128], dst[128];
    normalize_path(raw_src, src, sizeof(src));
    normalize_path(raw_dst, dst, sizeof(dst));
    long sfd = syscall6(257, -100, (long)(uintptr_t)src, 0, 0, 0, 0);
    if (sfd < 0) {
        puts_raw("cp: cannot open source ");
        puts_raw(src);
        puts_raw("\n");
        return -1;
    }
    // O_WRONLY | O_CREAT | O_TRUNC = 1 | 0x40 | 0x200 = 0x241
    long dfd = syscall6(257, -100, (long)(uintptr_t)dst, 0x241, 0644, 0, 0);
    if (dfd < 0) {
        syscall3(3, sfd, 0, 0);
        puts_raw("cp: cannot create destination ");
        puts_raw(dst);
        puts_raw("\n");
        return -1;
    }
    char buf[256];
    int status = 0;
    for (;;) {
        long n = syscall3(0, sfd, (long)(uintptr_t)buf, sizeof(buf));
        if (n < 0) {
            status = -1;
            break;
        }
        if (n == 0) break;
        if (syscall3(1, dfd, (long)(uintptr_t)buf, n) != n) {
            status = -1;
            break;
        }
    }
    syscall3(3, sfd, 0, 0);
    syscall3(3, dfd, 0, 0);
    return status;
}

static int cmd_mv(const char *raw_src, const char *raw_dst) {
    char src[128], dst[128];
    normalize_path(raw_src, src, sizeof(src));
    normalize_path(raw_dst, dst, sizeof(dst));
    if (syscall3(82, (long)(uintptr_t)src, (long)(uintptr_t)dst, 0) != 0) {
        puts_raw("mv: failed\n");
        return -1;
    }
    return 0;
}

static int cmd_echo(int argc, char **argv) {
    // Support simple output redirection: `echo hello world > /NOTE.TXT`
    int redir_idx = -1;
    for (int i = 1; i < argc; i++) {
        if (s_eq(argv[i], ">") && i + 1 < argc) {
            redir_idx = i;
            break;
        }
    }
    long out_fd = 1;
    int end_idx = argc;
    if (redir_idx > 0) {
        char path[128];
        normalize_path(argv[redir_idx + 1], path, sizeof(path));
        out_fd = syscall6(257, -100, (long)(uintptr_t)path, 0x241, 0644, 0, 0);
        if (out_fd < 0) {
            puts_raw("echo: cannot open ");
            puts_raw(path);
            puts_raw("\n");
            return -1;
        }
        end_idx = redir_idx;
    }
    for (int i = 1; i < end_idx; i++) {
        if (i > 1) syscall3(1, out_fd, (long)(uintptr_t)" ", 1);
        syscall3(1, out_fd, (long)(uintptr_t)argv[i], (long)s_len(argv[i]));
    }
    syscall3(1, out_fd, (long)(uintptr_t)"\n", 1);
    if (out_fd != 1) {
        syscall3(3, out_fd, 0, 0);
    }
    return 0;
}

static int resolve_in_path(const char *cmd, char *out, size_t cap) {
    const char *dirs[3] = { "/bin/", "/c/Windows/System32/", "/boot/" };
    const char *exts[4] = { "", ".elf", ".exe", ".macho" };
    int has_dot = 0;
    for (size_t i = 0; cmd[i]; i++) {
        if (cmd[i] == '.') {
            has_dot = 1;
            break;
        }
    }
    int max_ext = has_dot ? 1 : 4;
    for (int d = 0; d < 3; d++) {
        for (int e = 0; e < max_ext; e++) {
            size_t p = 0;
            for (size_t i = 0; dirs[d][i] && p + 1 < cap; i++) out[p++] = dirs[d][i];
            for (size_t i = 0; cmd[i] && p + 1 < cap; i++) out[p++] = cmd[i];
            for (size_t i = 0; exts[e][i] && p + 1 < cap; i++) out[p++] = exts[e][i];
            out[p] = '\0';
            if (syscall3(21, (long)(uintptr_t)out, 0, 0) == 0) {
                return 0;
            }
        }
    }
    return -1;
}

static int g_last_rc = 0;

#define MAX_ENV 24
#define ENV_ENTRY_CAP 128
static char g_env_buf[MAX_ENV][ENV_ENTRY_CAP];
static int g_env_count = 0;

static void s_copy(char *dst, const char *src, size_t cap) {
    size_t i = 0;
    while (src[i] && i + 1 < cap) {
        dst[i] = src[i];
        i++;
    }
    dst[i] = '\0';
}

static int s_starts_with(const char *s, const char *pfx) {
    size_t i = 0;
    while (pfx[i]) {
        if (s[i] != pfx[i]) return 0;
        i++;
    }
    return 1;
}

static void init_env(void) {
    g_env_count = 0;
    s_copy(g_env_buf[g_env_count++], "PATH=/bin:/c/Windows/System32:/boot", ENV_ENTRY_CAP);
    s_copy(g_env_buf[g_env_count++], "HOME=/home/roket", ENV_ENTRY_CAP);
    s_copy(g_env_buf[g_env_count++], "USER=roket", ENV_ENTRY_CAP);
    s_copy(g_env_buf[g_env_count++], "TERM=xterm-256color", ENV_ENTRY_CAP);
}

static const char *env_get(const char *key) {
    size_t klen = s_len(key);
    for (int i = 0; i < g_env_count; i++) {
        size_t j = 0;
        while (j < klen && g_env_buf[i][j] == key[j]) j++;
        if (j == klen && g_env_buf[i][j] == '=') {
            return &g_env_buf[i][j + 1];
        }
    }
    return NULL;
}

static void env_set(const char *kv) {
    size_t klen = 0;
    while (kv[klen] && kv[klen] != '=') klen++;
    if (klen == 0 || kv[klen] != '=') return;
    for (int i = 0; i < g_env_count; i++) {
        size_t j = 0;
        while (j < klen && g_env_buf[i][j] == kv[j]) j++;
        if (j == klen && g_env_buf[i][j] == '=') {
            s_copy(g_env_buf[i], kv, ENV_ENTRY_CAP);
            return;
        }
    }
    if (g_env_count < MAX_ENV) {
        s_copy(g_env_buf[g_env_count++], kv, ENV_ENTRY_CAP);
    }
}

static void env_unset(const char *key) {
    size_t klen = s_len(key);
    for (int i = 0; i < g_env_count; i++) {
        size_t j = 0;
        while (j < klen && g_env_buf[i][j] == key[j]) j++;
        if (j == klen && g_env_buf[i][j] == '=') {
            for (int m = i; m + 1 < g_env_count; m++) {
                s_copy(g_env_buf[m], g_env_buf[m + 1], ENV_ENTRY_CAP);
            }
            g_env_count--;
            return;
        }
    }
}

static void build_envp(char *out[MAX_ENV + 1]) {
    for (int i = 0; i < g_env_count; i++) {
        out[i] = g_env_buf[i];
    }
    out[g_env_count] = NULL;
}

static void fmt_i64(char *out, size_t cap, long v) {
    char tmp[24];
    size_t p = 0;
    size_t i = 0;
    if (v < 0) {
        if (p + 1 < cap) out[p++] = '-';
        v = -v;
    }
    if (v == 0) {
        tmp[i++] = '0';
    } else {
        while (v > 0 && i < sizeof(tmp)) {
            tmp[i++] = (char)('0' + (v % 10));
            v /= 10;
        }
    }
    while (i > 0 && p + 1 < cap) out[p++] = tmp[--i];
    out[p] = '\0';
}

#define MAX_JOBS 8
struct sh_job {
    int in_use;
    int id;
    long pid;
    char cmd[64];
};
static struct sh_job g_jobs[MAX_JOBS];
static int g_next_job_id = 1;

static int job_add(long pid, const char *cmd) {
    for (int i = 0; i < MAX_JOBS; i++) {
        if (!g_jobs[i].in_use) {
            g_jobs[i].in_use = 1;
            g_jobs[i].id = g_next_job_id++;
            g_jobs[i].pid = pid;
            s_copy(g_jobs[i].cmd, cmd, sizeof(g_jobs[i].cmd));
            return g_jobs[i].id;
        }
    }
    return -1;
}

static int cmd_jobs(void) {
    char num[24];
    for (int i = 0; i < MAX_JOBS; i++) {
        if (!g_jobs[i].in_use) continue;
        int32_t wstatus = 0;
        long w = syscall6(61, g_jobs[i].pid, (long)(uintptr_t)&wstatus, 1 /* WNOHANG */, 0, 0, 0);
        int done = (w == g_jobs[i].pid);
        puts_raw("[");
        fmt_i64(num, sizeof(num), g_jobs[i].id);
        puts_raw(num);
        puts_raw(done ? "] Done    " : "] Running ");
        fmt_i64(num, sizeof(num), g_jobs[i].pid);
        puts_raw(num);
        puts_raw(" ");
        puts_raw(g_jobs[i].cmd);
        puts_raw("\n");
        if (done) g_jobs[i].in_use = 0;
    }
    return 0;
}

static void restore_shell_tty(void);

static int cmd_fg(const char *arg) {
    int target_id = -1;
    if (arg && arg[0]) {
        target_id = 0;
        for (size_t i = 0; arg[i] >= '0' && arg[i] <= '9'; i++) {
            target_id = target_id * 10 + (arg[i] - '0');
        }
    }
    int slot = -1;
    for (int i = MAX_JOBS - 1; i >= 0; i--) {
        if (!g_jobs[i].in_use) continue;
        if (target_id < 0 || g_jobs[i].id == target_id) {
            slot = i;
            break;
        }
    }
    if (slot < 0) {
        puts_raw("fg: no matching job\n");
        return -1;
    }
    long pid = g_jobs[slot].pid;
    g_jobs[slot].in_use = 0;
    int32_t wstatus = -1;
    long w = syscall6(61, pid, (long)(uintptr_t)&wstatus, 0, 0, 0, 0);
    restore_shell_tty();
    if (w != pid) return -1;
    return (wstatus >> 8) & 0xFF;
}

static void expand_env_vars(const char *in, char *out, size_t cap) {
    size_t j = 0;
    int in_squote = 0;
    for (size_t i = 0; in[i] && j + 1 < cap; ) {
        char c = in[i];
        if (c == '\'') {
            in_squote = !in_squote;
            out[j++] = in[i++];
            continue;
        }
        if (!in_squote && c == '$') {
            if (in[i + 1] == '?') {
                char num[24];
                fmt_i64(num, sizeof(num), g_last_rc);
                for (size_t k = 0; num[k] && j + 1 < cap; k++) out[j++] = num[k];
                i += 2;
                continue;
            }
            char key[48];
            size_t kl = 0;
            size_t m = i + 1;
            while (kl + 1 < sizeof(key)) {
                char ch = in[m];
                if ((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') ||
                    (ch >= '0' && ch <= '9') || ch == '_') {
                    key[kl++] = ch;
                    m++;
                } else {
                    break;
                }
            }
            if (kl > 0) {
                key[kl] = '\0';
                const char *val = env_get(key);
                if (val) {
                    for (size_t k = 0; val[k] && j + 1 < cap; k++) out[j++] = val[k];
                }
                i = m;
                continue;
            }
        }
        out[j++] = in[i++];
    }
    out[j] = '\0';
}

static int cmd_exec_in_child(char **argv) __attribute__((noreturn));
static int cmd_exec_in_child(char **argv) {
    char path[128];
    char *envp[MAX_ENV + 1];
    build_envp(envp);
    normalize_path(argv[0], path, sizeof(path));
    argv[0] = path;
    syscall3(59, (long)(uintptr_t)path, (long)(uintptr_t)argv, (long)(uintptr_t)envp);
    puts_raw("sh: exec failed: ");
    puts_raw(path);
    puts_raw("\n");
    sys_exit(127);
}

static void restore_shell_tty(void) {
    /* Reset stdin (FD 0) to blocking mode in case a foreground TUI app (like Edit)
     * enabled O_NONBLOCK on the shared open file description before exiting. */
    syscall3(72, 0, 4, 0); /* fcntl(0, F_SETFL, 0) */
    uint8_t cooked_tio[36];
    for (int i = 0; i < 36; i++) cooked_tio[i] = 0;
    /* c_iflag = BRKINT|ICRNL|IXON (0x0501), c_oflag = OPOST (1), c_cflag = CS8 (0x30),
     * c_lflag = ICANON|ECHO (0x0A), c_cc[VMIN=6] = 1 */
    cooked_tio[0] = 0x01; cooked_tio[1] = 0x05;
    cooked_tio[4] = 0x01;
    cooked_tio[8] = 0x30;
    cooked_tio[12] = 0x0A;
    cooked_tio[17 + 6] = 1;
    syscall3(16, 0, 0x5402, (long)(uintptr_t)cooked_tio); /* ioctl(0, TCSETS, &cooked_tio) */
}

static int cmd_exec(char **argv) {
    char path[128];
    normalize_path(argv[0], path, sizeof(path));
    char *saved = argv[0];
    argv[0] = path;

    long pid = syscall3(57, 0, 0, 0);
    if (pid < 0) {
        argv[0] = saved;
        return -1;
    }
    if (pid == 0) {
        char *envp[MAX_ENV + 1];
        build_envp(envp);
        syscall3(59, (long)(uintptr_t)path, (long)(uintptr_t)argv, (long)(uintptr_t)envp);
        puts_raw("sh: exec failed: ");
        puts_raw(path);
        puts_raw("\n");
        sys_exit(127);
    }
    argv[0] = saved;
    int32_t wstatus = -1;
    long w = syscall6(61, pid, (long)(uintptr_t)&wstatus, 0, 0, 0, 0);
    restore_shell_tty();
    if (w != pid) return -1;
    return (wstatus >> 8) & 0xFF;
}

static int run_single_command(char *raw_line, int in_pipeline_child) {
    char expanded[256];
    expand_env_vars(raw_line, expanded, sizeof(expanded));

    char *raw_argv[16];
    int raw_argc = 0;
    char *p = expanded;
    while (*p && raw_argc < 15) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
        if (!*p) break;
        if (*p == '"' || *p == '\'') {
            char quote = *p++;
            raw_argv[raw_argc++] = p;
            while (*p && *p != quote) p++;
            if (*p == quote) *p++ = '\0';
        } else {
            raw_argv[raw_argc++] = p;
            while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
            if (*p) *p++ = '\0';
        }
    }
    raw_argv[raw_argc] = NULL;
    if (raw_argc == 0) return 0;

    // Extract redirections (<, >, >>, 2>&1) cleanly for builtins and external commands.
    char *argv[16];
    int argc = 0;
    const char *redir_in = NULL;
    const char *redir_out = NULL;
    int redir_append = 0;
    int redir_err_to_out = 0;

    for (int i = 0; i < raw_argc; i++) {
        if (s_eq(raw_argv[i], "<") && i + 1 < raw_argc) {
            redir_in = raw_argv[++i];
        } else if (s_eq(raw_argv[i], ">>") && i + 1 < raw_argc) {
            redir_out = raw_argv[++i];
            redir_append = 1;
        } else if (s_eq(raw_argv[i], ">") && i + 1 < raw_argc) {
            redir_out = raw_argv[++i];
            redir_append = 0;
        } else if (s_eq(raw_argv[i], "2>&1")) {
            redir_err_to_out = 1;
        } else {
            argv[argc++] = raw_argv[i];
        }
    }
    argv[argc] = NULL;
    if (argc == 0) return 0;

    int saved_in = -1, saved_out = -1, saved_err = -1;
    int rc = 0;
    if (redir_in) {
        char pbuf[128];
        normalize_path(redir_in, pbuf, sizeof(pbuf));
        long fd = syscall6(257, -100, (long)(uintptr_t)pbuf, 0 /* O_RDONLY */, 0, 0, 0);
        if (fd < 0) {
            puts_raw("sh: cannot open input: ");
            puts_raw(pbuf);
            puts_raw("\n");
            return -1;
        }
        if (!in_pipeline_child) saved_in = (int)syscall3(32, 0, 0, 0);
        syscall3(33, fd, 0, 0);
        syscall3(3, fd, 0, 0);
    }
    if (redir_out) {
        char pbuf[128];
        normalize_path(redir_out, pbuf, sizeof(pbuf));
        long flags = redir_append ? 0x441 /* O_WRONLY|O_CREAT|O_APPEND */ : 0x241 /* O_WRONLY|O_CREAT|O_TRUNC */;
        long fd = syscall6(257, -100, (long)(uintptr_t)pbuf, flags, 0644, 0, 0);
        if (fd < 0) {
            if (saved_in >= 0) { syscall3(33, saved_in, 0, 0); syscall3(3, saved_in, 0, 0); }
            puts_raw("sh: cannot open output: ");
            puts_raw(pbuf);
            puts_raw("\n");
            return -1;
        }
        if (!in_pipeline_child) saved_out = (int)syscall3(32, 1, 0, 0);
        syscall3(33, fd, 1, 0);
        syscall3(3, fd, 0, 0);
    }
    if (redir_err_to_out) {
        if (!in_pipeline_child) saved_err = (int)syscall3(32, 2, 0, 0);
        syscall3(33, 1, 2, 0);
    }

    if (s_ieq(argv[0], "help") || s_eq(argv[0], "?")) {
        puts_raw("Linux / Windows commands (FAT32 persistent):\n");
        puts_raw("  ls [dir]  | dir [dir]      List directory (default: current)\n");
        puts_raw("  cd <dir>  | pwd            Change or show current directory\n");
        puts_raw("  cat <f>   | type <f>       Print file contents\n");
        puts_raw("  touch <f>                  Create empty file (VFAT LFN supported)\n");
        puts_raw("  mkdir <d> | md <d>         Create directory (VFAT LFN supported)\n");
        puts_raw("  rm <f>    | del <f>        Delete file\n");
        puts_raw("  rmdir <d> | rd <d>         Remove empty directory\n");
        puts_raw("  cp <a> <b>| copy <a> <b>   Copy file\n");
        puts_raw("  mv <a> <b>| ren <a> <b>    Rename or move file/directory\n");
        puts_raw("  echo <txt> [>|>> <file>]   Print or redirect output\n");
        puts_raw("  export K=V | unset K | env Environment variables ($VAR, $?)\n");
        puts_raw("  cmd & | jobs | fg [id]     Background job control\n");
        puts_raw("  cmd1 | cmd2 [< f > f 2>&1] Multi-ABI pipes & redirections\n");
        puts_raw("  ping <ip> | http <ip> [p]  ICMP / HTTP client\n");
        puts_raw("  nslookup <name> [server]   DNS A query over UDP (default 10.0.2.3)\n");
        puts_raw("  uname|ver, pwd|cd, clear|cls, exit|quit\n");
        puts_raw("Apps: edit, grep, wc, head, hexdump, roket-box, sysinfo, reg, findstr\n");
        rc = 0;
        goto done;
    }
    if (s_ieq(argv[0], "export")) {
        if (argc < 2) {
            for (int i = 0; i < g_env_count; i++) {
                puts_raw(g_env_buf[i]);
                puts_raw("\n");
            }
        } else {
            env_set(argv[1]);
        }
        rc = 0;
        goto done;
    }
    if (s_ieq(argv[0], "unset")) {
        if (argc >= 2) env_unset(argv[1]);
        rc = 0;
        goto done;
    }
    if (s_ieq(argv[0], "env")) {
        for (int i = 0; i < g_env_count; i++) {
            puts_raw(g_env_buf[i]);
            puts_raw("\n");
        }
        rc = 0;
        goto done;
    }
    if (s_ieq(argv[0], "jobs")) {
        rc = cmd_jobs();
        goto done;
    }
    if (s_ieq(argv[0], "fg")) {
        rc = cmd_fg(argc > 1 ? argv[1] : NULL);
        goto done;
    }
    if (s_ieq(argv[0], "uname") || s_ieq(argv[0], "ver")) { rc = cmd_uname(); goto done; }
    if (s_ieq(argv[0], "pwd")) { rc = cmd_pwd(); goto done; }
    if (s_ieq(argv[0], "cd")) { rc = argc > 1 ? cmd_cd(argv[1]) : cmd_pwd(); goto done; }
    if (s_ieq(argv[0], "ls")) { rc = cmd_ls(argc > 1 ? argv[1] : ".", 0); goto done; }
    if (s_ieq(argv[0], "dir")) { rc = cmd_ls(argc > 1 ? argv[1] : ".", 1); goto done; }
    if (s_ieq(argv[0], "cat") || s_ieq(argv[0], "type")) {
        if (argc < 2) {
            if (s_ieq(argv[0], "cat")) { rc = cmd_cat(NULL); goto done; }
            puts_raw("usage: type <file>\n");
            rc = -1;
            goto done;
        }
        rc = cmd_cat(argv[1]);
        goto done;
    }
    if (s_ieq(argv[0], "touch")) {
        if (argc < 2) { puts_raw("usage: touch <file>\n"); rc = -1; goto done; }
        rc = cmd_touch(argv[1]);
        goto done;
    }
    if (s_ieq(argv[0], "mkdir") || s_ieq(argv[0], "md")) {
        if (argc < 2) { puts_raw("usage: mkdir/md <dir>\n"); rc = -1; goto done; }
        rc = cmd_mkdir(argv[1]);
        goto done;
    }
    if (s_ieq(argv[0], "rm") || s_ieq(argv[0], "del")) {
        if (argc < 2) { puts_raw("usage: rm/del <file>\n"); rc = -1; goto done; }
        rc = cmd_rm(argv[1], 0);
        goto done;
    }
    if (s_ieq(argv[0], "rmdir") || s_ieq(argv[0], "rd")) {
        if (argc < 2) { puts_raw("usage: rmdir/rd <dir>\n"); rc = -1; goto done; }
        rc = cmd_rm(argv[1], 1);
        goto done;
    }
    if (s_ieq(argv[0], "cp") || s_ieq(argv[0], "copy")) {
        if (argc < 3) { puts_raw("usage: cp/copy <src> <dst>\n"); rc = -1; goto done; }
        rc = cmd_cp(argv[1], argv[2]);
        goto done;
    }
    if (s_ieq(argv[0], "mv") || s_ieq(argv[0], "ren")) {
        if (argc < 3) { puts_raw("usage: mv/ren <src> <dst>\n"); rc = -1; goto done; }
        rc = cmd_mv(argv[1], argv[2]);
        goto done;
    }
    if (s_ieq(argv[0], "echo")) { rc = cmd_echo(argc, argv); goto done; }
    if (s_ieq(argv[0], "ping")) {
        if (argc < 2) { puts_raw("usage: ping <a.b.c.d>\n"); rc = -1; goto done; }
        rc = cmd_ping(argv[1]);
        goto done;
    }
    if (s_ieq(argv[0], "http")) {
        if (argc < 2) { puts_raw("usage: http <a.b.c.d> [path]\n"); rc = -1; goto done; }
        rc = cmd_http(argv[1], argc > 2 ? argv[2] : "/");
        goto done;
    }
    if (s_ieq(argv[0], "nslookup")) {
        if (argc < 2) { puts_raw("usage: nslookup <name> [server]\n"); rc = -1; goto done; }
        rc = cmd_nslookup(argv[1], argc > 2 ? argv[2] : NULL);
        goto done;
    }
    if (s_ieq(argv[0], "clear") || s_ieq(argv[0], "cls")) {
        char ff = 0x0C;
        syscall3(1, 1, (long)(uintptr_t)&ff, 1);
        rc = 0;
        goto done;
    }
    if (s_ieq(argv[0], "exit") || s_ieq(argv[0], "quit")) sys_exit(0);
    if (argv[0][0] == '/' || argv[0][0] == '\\' || (argv[0][0] == '.' && argv[0][1] == '/')) {
        if (in_pipeline_child) cmd_exec_in_child(argv);
        rc = cmd_exec(argv);
        goto done;
    }

    // Search hybrid PATH (/bin, /c/Windows/System32, /boot) with optional .elf/.exe/.macho extension.
    char resolved[128];
    if (resolve_in_path(argv[0], resolved, sizeof(resolved)) == 0) {
        char *orig = argv[0];
        argv[0] = resolved;
        if (in_pipeline_child) cmd_exec_in_child(argv);
        rc = cmd_exec(argv);
        argv[0] = orig;
        goto done;
    }

    puts_raw("sh: unknown command: ");
    puts_raw(argv[0]);
    puts_raw(" (type 'help')\n");
    rc = -1;

done:
    if (saved_err >= 0) { syscall3(33, saved_err, 2, 0); syscall3(3, saved_err, 0, 0); }
    if (saved_out >= 0) { syscall3(33, saved_out, 1, 0); syscall3(3, saved_out, 0, 0); }
    if (saved_in >= 0) { syscall3(33, saved_in, 0, 0); syscall3(3, saved_in, 0, 0); }
    return rc;
}

static int run_pipeline(char **stages, int stage_count) {
    int32_t pipes[3][2];
    for (int i = 0; i < stage_count - 1; i++) {
        if (syscall3(293, (long)(uintptr_t)pipes[i], 0, 0) != 0) {
            for (int j = 0; j < i; j++) {
                syscall3(3, pipes[j][0], 0, 0);
                syscall3(3, pipes[j][1], 0, 0);
            }
            puts_raw("sh: pipe failed\n");
            return -1;
        }
    }

    long pids[4] = { -1, -1, -1, -1 };
    int spawned = 0;
    for (int i = 0; i < stage_count; i++) {
        long pid = syscall3(57, 0, 0, 0);
        if (pid < 0) {
            break;
        }
        if (pid == 0) {
            if (i > 0) {
                syscall3(33, pipes[i - 1][0], 0, 0);
            }
            if (i < stage_count - 1) {
                syscall3(33, pipes[i][1], 1, 0);
            }
            for (int j = 0; j < stage_count - 1; j++) {
                syscall3(3, pipes[j][0], 0, 0);
                syscall3(3, pipes[j][1], 0, 0);
            }
            int rc = run_single_command(stages[i], 1);
            sys_exit(rc == 0 ? 0 : 1);
        }
        pids[spawned++] = pid;
    }

    for (int i = 0; i < stage_count - 1; i++) {
        syscall3(3, pipes[i][0], 0, 0);
        syscall3(3, pipes[i][1], 0, 0);
    }

    int last_rc = (spawned == stage_count) ? 0 : -1;
    for (int i = 0; i < spawned; i++) {
        int32_t wstatus = -1;
        long w = syscall6(61, pids[i], (long)(uintptr_t)&wstatus, 0, 0, 0, 0);
        if (w != pids[i]) {
            last_rc = -1;
        } else if (i == stage_count - 1) {
            last_rc = (wstatus >> 8) & 0xFF;
        }
    }
    return last_rc;
}

static int run_line(char *line) {
    // Detect trailing background operator `&` outside quotes.
    size_t len = s_len(line);
    while (len > 0 && (line[len - 1] == ' ' || line[len - 1] == '\t' || line[len - 1] == '\n' || line[len - 1] == '\r')) {
        line[--len] = '\0';
    }
    int bg = 0;
    if (len > 0 && line[len - 1] == '&' && (len == 1 || line[len - 2] != '>')) {
        bg = 1;
        line[--len] = '\0';
        while (len > 0 && (line[len - 1] == ' ' || line[len - 1] == '\t')) line[--len] = '\0';
    }
    if (len == 0) return 0;

    char bg_label[64];
    s_copy(bg_label, line, sizeof(bg_label));
    if (bg) {
        long pid = syscall3(57, 0, 0, 0);
        if (pid < 0) {
            puts_raw("sh: fork failed\n");
            g_last_rc = -1;
            return -1;
        }
        if (pid == 0) {
            int rc = run_line(line);
            sys_exit(rc == 0 ? 0 : 1);
        }
        int jid = job_add(pid, bg_label);
        char num[24];
        puts_raw("[");
        fmt_i64(num, sizeof(num), jid);
        puts_raw(num);
        puts_raw("] ");
        fmt_i64(num, sizeof(num), pid);
        puts_raw(num);
        puts_raw("\n");
        g_last_rc = 0;
        return 0;
    }

    char *stages[4];
    int stage_count = 0;
    char *seg_start = line;
    char quote = 0;

    for (char *p = line; ; p++) {
        char c = *p;
        if (quote) {
            if (c == quote) quote = 0;
        } else if (c == '"' || c == '\'') {
            quote = c;
        } else if (c == '|' || c == '\0') {
            if (c == '|') *p = '\0';
            while (*seg_start == ' ' || *seg_start == '\t') seg_start++;
            if (stage_count < 4) {
                stages[stage_count++] = seg_start;
            } else {
                puts_raw("sh: pipeline too long (max 4 stages)\n");
                g_last_rc = -1;
                return -1;
            }
            if (c == '\0') break;
            seg_start = p + 1;
        }
    }

    int rc;
    if (stage_count <= 1) {
        rc = run_single_command(line, 0);
    } else {
        for (int i = 0; i < stage_count; i++) {
            if (stages[i][0] == '\0') {
                puts_raw("sh: invalid empty stage in pipeline\n");
                g_last_rc = -1;
                return -1;
            }
        }
        rc = run_pipeline(stages, stage_count);
    }
    g_last_rc = rc;
    return rc;
}

#define MAX_HISTORY 16
static char g_hist[MAX_HISTORY][128];
static int g_hist_count = 0;

static void set_tty_raw_noecho(void) {
    uint8_t tio[36];
    for (int i = 0; i < 36; i++) tio[i] = 0;
    tio[17 + 6] = 1; /* VMIN = 1 */
    syscall3(16, 0, 0x5402, (long)(uintptr_t)tio);
}

static void hist_push(const char *line) {
    if (!line[0]) return;
    if (g_hist_count > 0 && s_eq(g_hist[g_hist_count - 1], line)) return;
    if (g_hist_count < MAX_HISTORY) {
        s_copy(g_hist[g_hist_count++], line, 128);
    } else {
        for (int i = 1; i < MAX_HISTORY; i++) {
            s_copy(g_hist[i - 1], g_hist[i], 128);
        }
        s_copy(g_hist[MAX_HISTORY - 1], line, 128);
    }
}

static void try_tab_complete(char *line, size_t *pos, size_t cap) {
    size_t start = *pos;
    while (start > 0 && line[start - 1] != ' ' && line[start - 1] != '\t') start--;
    const char *pfx = &line[start];
    size_t plen = *pos - start;
    if (plen == 0) return;

    static const char *const builtins[] = {
        "help", "uname", "ver", "pwd", "cd", "ls", "dir", "cat", "type",
        "touch", "mkdir", "rm", "rmdir", "cp", "mv", "echo", "export",
        "unset", "env", "jobs", "fg", "ping", "http", "nslookup", "clear", "exit", NULL
    };
    for (int i = 0; builtins[i]; i++) {
        if (s_starts_with(builtins[i], pfx)) {
            const char *rest = builtins[i] + plen;
            for (size_t k = 0; rest[k] && *pos + 1 < cap; k++) {
                line[(*pos)++] = rest[k];
                syscall3(1, 1, (long)(uintptr_t)&rest[k], 1);
            }
            return;
        }
    }
}

__attribute__((used)) static void sh_main(uint64_t *initial_sp) {
    init_env();
    uint64_t argc = initial_sp[0];
    char **argv = (char **)(initial_sp + 1);

    if (argc >= 2 && s_eq(argv[1], "--test")) {
        char l1[] = "uname";
        char l2[] = "cd /boot";
        char l3[] = "ls";
        char l4[] = "dir";
        char l5[] = "cd limine";
        char l6[] = "type limine.conf";
        char l7[] = "cd /";
        char l8[] = "mkdir ROKETDIR";
        char l9[] = "cd ROKETDIR";
        char l10[] = "echo hello-fat32 > TEST.TXT";
        char l11[] = "cp TEST.TXT COPY.TXT";
        char l12[] = "cat COPY.TXT";
        char l13[] = "rm TEST.TXT";
        char l14[] = "del COPY.TXT";
        char l15[] = "cd ..";
        char l16[] = "rmdir ROKETDIR";
        char l17[] = "win32_app.exe";
        char l18[] = "fb_demo";
        char l19[] = "win_gfx";
        char l20[] = "ping 10.0.2.2";
        char l21[] = "win_net.exe";
        char l22[] = "mac_app";
        char l23[] = "http 10.0.2.100 /";
        char l24[] = "dyn_app";
        char l25[] = "net_opts";
        char l26[] = "ls /dev";
        char l27[] = "cat /etc/os-release";
        char l28[] = "cd /c/Temp";
        char l29[] = "cat WIN32.TXT";
        char l30[] = "cd \"/c/Program Files/RoketDemo\"";
        char l31[] = "cat config.json";
        char l32[] = "cd /home/roket";
        char l33[] = "echo pipe-builtin-ok | cat";
        char l34[] = "echo hello-from-linux | win32_app --pipe-tag | mac_app --pipe-verify";
        char l35[] = "std_app";
        char l36[] = "win_std_app --from-shell";
        char l37[] = "cat /c/Windows/System32/config/system.reg";
        char l38[] = "cat /etc/os-release | grep roket";
        char l39[] = "wc /etc/os-release";
        char l40[] = "head -n 2 /etc/os-release";
        char l41[] = "hexdump -n 16 /etc/hostname";
        char l42[] = "roket-box find /c/Windows";
        char l43[] = "sysinfo | findstr ProductName";
        char l44[] = "reg add HKLM\\Software\\Roket\\Cli /v Status /t REG_SZ /d phase6-ok";
        char l45[] = "reg query HKLM\\Software\\Roket\\Cli /v Status | grep phase6-ok";
        char l46[] = "export ROKET_VAR=hello-env";
        char l47[] = "env | grep ROKET_VAR=hello-env";
        char l48[] = "echo $ROKET_VAR | grep hello-env";
        char l49[] = "echo line1 > /tmp/sh_redir.txt";
        char l50[] = "echo line2 >> /tmp/sh_redir.txt";
        char l51[] = "wc -l < /tmp/sh_redir.txt | grep 2";
        char l52[] = "ls /no_such_dir_xyz 2>&1 | grep cannot";
        char l53[] = "roket-box wc /etc/os-release &";
        char l54[] = "fg";
        char l55[] = "jobs";
        char l56[] = "pty_test";
        char l57[] = "cat /mnt/ext4/hello.txt | grep hello-from-ext4";
        char l58[] = "cat /mnt/ext4/latest.txt | grep hello-from-ext4";
        char l59[] = "echo ext4-write-ok > /mnt/ext4/written.txt";
        char l60[] = "cat /mnt/ext4/written.txt | grep ext4-write-ok";
        char l61[] = "curl http://10.0.2.100/ | grep roket-tcp-http-ok";
        char l62[] = "curl -i http://10.0.2.100/ | grep \"200 OK\"";
        char l63[] = "/bin/sh -c 'X=roket; if [ \"$X\" = \"roket\" ]; then echo sh-if-ok; fi' | grep sh-if-ok";
        char l64[] = "/bin/sh -c 'for i in a b c; do echo item-$i; done' | grep item-b";
        char l65[] = "/bin/sh -c 'N=$(wc -l < /etc/os-release); echo lines=$N' | grep lines=";
        char l66[] = "/bin/sh /home/roket/demo.sh | grep demo-sh-ok";
        char l67[] = "ipc_test";
        char l68[] = "roket-systemd &";
        char l69[] = "systemctl list-units | grep roket-motd.service";
        char l70[] = "systemctl start roket-motd.service | grep active";
        char l71[] = "systemctl status roket-motd.service | grep active";
        char l72[] = "systemctl shutdown";
        char l73[] = "services --boot";
        char l74[] = "sc query RoketWinSvc | grep RUNNING";
        char l75[] = "sc create DemoSvc binPath= C:\\Windows\\System32\\sysinfo.exe";
        char l76[] = "sc query DemoSvc | grep sysinfo.exe";
        char l77[] = "launchd --list | grep com.roket.agent";
        char l78[] = "roket-wayland --demo";
        char l79[] = "gui_ipc_test";
        char l80[] = "drm_input_test";
        char l81[] = "services_test";
        char l82[] = "musl_dyn_test";
        char l83[] = "libseat_test";
        char l84[] = "glib_test";
        char l85[] = "xfce_core_test";
        char l86[] = "gfx_stack_test";
        char l87[] = "text_stack_test";
        char l88[] = "pango_test";
        char l89[] = "gtk_prereqs_test";
        char l90[] = "gtk3_test";
        char l91[] = "roket-session --test";
        char l92[] = "xfce4ui_test";
        char l93[] = "thunar --version | grep thunar";
        if (run_line(l1) != 0) sys_exit(1);
        if (run_line(l2) != 0) sys_exit(2);
        if (run_line(l3) != 0) sys_exit(3);
        if (run_line(l4) != 0) sys_exit(4);
        if (run_line(l5) != 0) sys_exit(5);
        if (run_line(l6) != 0) sys_exit(6);
        if (run_line(l7) != 0) sys_exit(7);
        if (run_line(l8) != 0) sys_exit(8);
        if (run_line(l9) != 0) sys_exit(9);
        if (run_line(l10) != 0) sys_exit(10);
        if (run_line(l11) != 0) sys_exit(11);
        if (run_line(l12) != 0) sys_exit(12);
        if (run_line(l13) != 0) sys_exit(13);
        if (run_line(l14) != 0) sys_exit(14);
        if (run_line(l15) != 0) sys_exit(15);
        if (run_line(l16) != 0) sys_exit(16);
        if (run_line(l17) != 0) sys_exit(17);
        if (run_line(l18) != 0) sys_exit(18);
        if (run_line(l19) != 0) sys_exit(19);
        if (run_line(l20) != 0) sys_exit(20);
        if (run_line(l21) != 0) sys_exit(21);
        if (run_line(l22) != 0) sys_exit(22);
        if (run_line(l23) != 0) sys_exit(23);
        if (run_line(l24) != 0) sys_exit(24);
        if (run_line(l25) != 0) sys_exit(25);
        if (run_line(l26) != 0) sys_exit(26);
        if (run_line(l27) != 0) sys_exit(27);
        if (run_line(l28) != 0) sys_exit(28);
        if (run_line(l29) != 0) sys_exit(29);
        if (run_line(l30) != 0) sys_exit(30);
        if (run_line(l31) != 0) sys_exit(31);
        if (run_line(l32) != 0) sys_exit(32);
        if (run_line(l33) != 0) sys_exit(33);
        if (run_line(l34) != 0) sys_exit(34);
        if (run_line(l35) != 0) sys_exit(35);
        if (run_line(l36) != 0) sys_exit(36);
        if (run_line(l37) != 0) sys_exit(37);
        if (run_line(l38) != 0) sys_exit(38);
        if (run_line(l39) != 0) sys_exit(39);
        if (run_line(l40) != 0) sys_exit(40);
        if (run_line(l41) != 0) sys_exit(41);
        if (run_line(l42) != 0) sys_exit(42);
        if (run_line(l43) != 0) sys_exit(43);
        if (run_line(l44) != 0) sys_exit(44);
        if (run_line(l45) != 0) sys_exit(45);
        if (run_line(l46) != 0) sys_exit(46);
        if (run_line(l47) != 0) sys_exit(47);
        if (run_line(l48) != 0) sys_exit(48);
        if (run_line(l49) != 0) sys_exit(49);
        if (run_line(l50) != 0) sys_exit(50);
        if (run_line(l51) != 0) sys_exit(51);
        if (run_line(l52) != 0) sys_exit(52);
        if (run_line(l53) != 0) sys_exit(53);
        if (run_line(l54) != 0) sys_exit(54);
        if (run_line(l55) != 0) sys_exit(55);
        if (run_line(l56) != 0) sys_exit(56);
        if (run_line(l61) != 0) sys_exit(61);
        if (run_line(l62) != 0) sys_exit(62);
        if (run_line(l63) != 0) sys_exit(63);
        if (run_line(l64) != 0) sys_exit(64);
        if (run_line(l65) != 0) sys_exit(65);
        if (run_line(l66) != 0) sys_exit(66);
        if (run_line(l67) != 0) sys_exit(67);
        if (run_line(l68) != 0) sys_exit(68);
        if (run_line(l69) != 0) sys_exit(69);
        if (run_line(l70) != 0) sys_exit(70);
        if (run_line(l71) != 0) sys_exit(71);
        if (run_line(l72) != 0) sys_exit(72);
        if (run_line(l73) != 0) sys_exit(73);
        if (run_line(l74) != 0) sys_exit(74);
        if (run_line(l75) != 0) sys_exit(75);
        if (run_line(l76) != 0) sys_exit(76);
        if (run_line(l77) != 0) sys_exit(77);
        if (run_line(l78) != 0) sys_exit(78);
        if (run_line(l79) != 0) sys_exit(79);
        if (run_line(l80) != 0) sys_exit(80);
        if (run_line(l81) != 0) sys_exit(81);
        if (run_line(l82) != 0) sys_exit(82);
        if (run_line(l83) != 0) sys_exit(83);
        if (run_line(l84) != 0) sys_exit(84);
        if (run_line(l85) != 0) sys_exit(85);
        if (run_line(l86) != 0) sys_exit(86);
        if (run_line(l87) != 0) sys_exit(87);
        if (run_line(l88) != 0) sys_exit(88);
        if (run_line(l89) != 0) sys_exit(89);
        if (run_line(l90) != 0) sys_exit(90);
        if (run_line(l91) != 0) sys_exit(91);
        if (run_line(l92) != 0) sys_exit(92);
        char l_reshell[] = "reshell --help";
        int rrc = run_line(l_reshell);
        if (rrc == 2) {
            puts_raw("[TEST:winrust-reshell] PASS (reshell.exe+rust-std+pe32+-146-imports+exit=2)\n");
        } else {
            puts_raw("[TEST:winrust-reshell] FAIL\n");
            sys_exit(93);
        }
        char l_topbar_test[] = "topbar --test";
        if (run_line(l_topbar_test) != 0) {
            puts_raw("[TEST:win32-desktop] FAIL\n");
            sys_exit(96);
        }
        char l_rsshell_dry[] = "rs-shell --dry-run";
        int rsdry_rc = run_line(l_rsshell_dry);
        if (rsdry_rc == 0) {
            puts_raw("[TEST:winrust-rs-shell-dryrun] PASS (rs-shell.exe+dry-run+exit=0)\n");
        } else {
            puts_raw("[TEST:winrust-rs-shell-dryrun] FAIL\n");
            sys_exit(94);
        }
        char l_rsshell_init[] = "rs-shell";
        int rsinit_rc = run_line(l_rsshell_init);
        if (rsinit_rc == 0) {
            puts_raw("[TEST:winrust-rs-shell-init] PASS (rs-shell.exe+run_shell+exit=0)\n");
        } else {
            puts_raw("[TEST:winrust-rs-shell-init] FAIL\n");
            sys_exit(95);
        }
        if (run_line(l93) != 0) sys_exit(93);
        long ext4_probe_fd = syscall6(257, -100, (long)(uintptr_t)"/mnt/ext4/hello.txt", 0, 0, 0, 0);
        if (ext4_probe_fd >= 0) {
            syscall3(3, ext4_probe_fd, 0, 0);
            if (run_line(l57) != 0) sys_exit(57);
            if (run_line(l58) != 0) sys_exit(58);
            if (run_line(l59) != 0) sys_exit(59);
            if (run_line(l60) != 0) sys_exit(60);
            puts_raw("[TEST:roket-sh] PASS (fhs+procfs+rust-std+win32-crt+registry+pipes-3os+devfs+gfx+net+cli-suite+pty+sh-env+redir+jobs+ext4+curl+posix-sh+ipc+inits-3os+wayland-xfce+gui-ipc+drm-input+musl-dyn+seatd-dbus+upstream-libseat+upstream-glib+upstream-xfce-core+upstream-gfx-stack+upstream-text-stack+upstream-pango+upstream-gtk-prereqs+upstream-gtk3+gtk3-wayland-window+upstream-libxfce4ui+roket-session+upstream-thunar)\n");
        } else {
            puts_raw("[TEST:roket-sh] PASS (fhs+procfs+rust-std+win32-crt+registry+pipes-3os+devfs+gfx+net+cli-suite+pty+sh-env+redir+jobs+curl+posix-sh+ipc+inits-3os+wayland-xfce+gui-ipc+drm-input+musl-dyn+seatd-dbus+upstream-libseat+upstream-glib+upstream-xfce-core+upstream-gfx-stack+upstream-text-stack+upstream-pango+upstream-gtk-prereqs+upstream-gtk3+gtk3-wayland-window+upstream-libxfce4ui+roket-session+upstream-thunar)\n");
        }
        sys_exit(0);
    }

    (void)syscall3(80, (long)(uintptr_t)"/home/roket", 0, 0);
    {
        long sd_pid = syscall3(57, 0, 0, 0);
        if (sd_pid == 0) {
            long null_fd = syscall6(257, -100, (long)(uintptr_t)"/dev/null", 0, 0, 0, 0);
            if (null_fd >= 0) {
                syscall3(33, null_fd, 0, 0);
                if (null_fd != 0) syscall3(3, null_fd, 0, 0);
            }
            char *sd_argv[2] = { "/bin/roket-systemd.elf", NULL };
            char *sd_envp[2] = { "PATH=/bin:/c/Windows/System32", NULL };
            syscall3(59, (long)(uintptr_t)"/bin/roket-systemd.elf", (long)(uintptr_t)sd_argv, (long)(uintptr_t)sd_envp);
            sys_exit(127);
        }
    }
    puts_raw("Welcome to roket hybrid shell (Linux ELF64 + Windows PE32+ + macOS Mach-O)\n");
    puts_raw("Default Windows shell launched at boot: rs-shell.exe (see cat /c/Users/roket/AppData/Local/rs-shell/log.txt, rs-shell --dry-run)\n");
    puts_raw("Try: ls /, ls /bin, dir /c/Windows/System32, cat /etc/os-release, systemctl list-units, sc query RoketWinSvc, launchd --list, roket-session --demo, roket-compositor --demo, help\n\n");
    char line[128];
    char cwd[128];
    for (;;) {
        if (syscall3(79, (long)(uintptr_t)cwd, sizeof(cwd), 0) > 1) {
            puts_raw("roket:");
            puts_raw(cwd);
            puts_raw("> ");
        } else {
            puts_raw("roket> ");
        }
        size_t pos = 0;
        int hist_idx = g_hist_count;
        set_tty_raw_noecho();
        while (pos + 1 < sizeof(line)) {
            char ch = 0;
            long n = syscall3(0, 0, (long)(uintptr_t)&ch, 1);
            if (n == -4 || ch == 0x03) {
                puts_raw("^C\n");
                pos = 0;
                break;
            }
            if (n == -11) {
                set_tty_raw_noecho();
                continue;
            }
            if (n <= 0) break;
            if (ch == '\n' || ch == '\r') {
                puts_raw("\n");
                break;
            }
            if (ch == '\b' || ch == 127) {
                if (pos > 0) {
                    pos--;
                    puts_raw("\b \b");
                }
                continue;
            }
            if (ch == '\t') {
                line[pos] = '\0';
                try_tab_complete(line, &pos, sizeof(line));
                continue;
            }
            if (ch == 0x1B) {
                char seq0 = 0, seq1 = 0;
                if (syscall3(0, 0, (long)(uintptr_t)&seq0, 1) == 1 && seq0 == '[' &&
                    syscall3(0, 0, (long)(uintptr_t)&seq1, 1) == 1) {
                    if (seq1 == 'A' && hist_idx > 0) {
                        hist_idx--;
                        while (pos > 0) { pos--; puts_raw("\b \b"); }
                        s_copy(line, g_hist[hist_idx], sizeof(line));
                        pos = s_len(line);
                        puts_raw(line);
                    } else if (seq1 == 'B' && hist_idx < g_hist_count) {
                        hist_idx++;
                        while (pos > 0) { pos--; puts_raw("\b \b"); }
                        if (hist_idx < g_hist_count) {
                            s_copy(line, g_hist[hist_idx], sizeof(line));
                            pos = s_len(line);
                            puts_raw(line);
                        } else {
                            line[0] = '\0';
                            pos = 0;
                        }
                    }
                }
                continue;
            }
            if (ch >= 0x20 && ch <= 0x7E) {
                line[pos++] = ch;
                syscall3(1, 1, (long)(uintptr_t)&ch, 1);
            }
        }
        restore_shell_tty();
        line[pos] = '\0';
        hist_push(line);
        run_line(line);
    }
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call sh_main\n\t"
        "ud2\n\t"
    );
}
