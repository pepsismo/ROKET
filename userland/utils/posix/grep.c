#include <stdint.h>
#include <stddef.h>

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

static void write_all(int fd, const char *buf, size_t n) {
    size_t off = 0;
    while (off < n) {
        long w = sc3(1, fd, (long)(uintptr_t)(buf + off), (long)(n - off));
        if (w <= 0) break;
        off += (size_t)w;
    }
}

static int to_lower(int c) {
    if (c >= 'A' && c <= 'Z') return c + 32;
    return c;
}

static int line_contains(const char *line, size_t llen, const char *pat, size_t plen, int icase) {
    if (plen == 0) return 1;
    if (plen > llen) return 0;
    for (size_t i = 0; i + plen <= llen; i++) {
        size_t j = 0;
        for (; j < plen; j++) {
            int a = (unsigned char)line[i + j];
            int b = (unsigned char)pat[j];
            if (icase) { a = to_lower(a); b = to_lower(b); }
            if (a != b) break;
        }
        if (j == plen) return 1;
    }
    return 0;
}

static void write_u64(int fd, uint64_t v) {
    char tmp[24];
    size_t i = 0;
    if (v == 0) {
        tmp[i++] = '0';
    } else {
        while (v > 0) {
            tmp[i++] = (char)('0' + (v % 10));
            v /= 10;
        }
    }
    for (size_t a = 0, b = i - 1; a < b; a++, b--) {
        char t = tmp[a]; tmp[a] = tmp[b]; tmp[b] = t;
    }
    tmp[i++] = '\n';
    write_all(fd, tmp, i);
}

__attribute__((used)) static void grep_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    char **argv = (char **)(sp + 1);

    int invert = 0, icase = 0, count_only = 0;
    uint64_t i = 1;
    while (i < argc && argv[i][0] == '-' && argv[i][1] != '\0') {
        for (size_t k = 1; argv[i][k]; k++) {
            if (argv[i][k] == 'v') invert = 1;
            else if (argv[i][k] == 'i') icase = 1;
            else if (argv[i][k] == 'c') count_only = 1;
        }
        i++;
    }
    if (i >= argc) {
        const char msg[] = "usage: grep [-v] [-i] [-c] <pattern> [file]\n";
        write_all(2, msg, sizeof(msg) - 1);
        sys_exit(2);
    }
    const char *pat = argv[i++];
    size_t plen = s_len(pat);
    int fd = 0;
    int opened = 0;
    if (i < argc) {
        long r = sc6(257, -100, (long)(uintptr_t)argv[i], 0, 0, 0, 0);
        if (r < 0) {
            const char msg[] = "grep: cannot open file\n";
            write_all(2, msg, sizeof(msg) - 1);
            sys_exit(2);
        }
        fd = (int)r;
        opened = 1;
    }

    char buf[512];
    char line[1024];
    size_t lpos = 0;
    uint64_t matches = 0;

    for (;;) {
        long n = sc3(0, fd, (long)(uintptr_t)buf, sizeof(buf));
        if (n <= 0) break;
        for (long j = 0; j < n; j++) {
            char ch = buf[j];
            if (ch == '\n') {
                int hit = line_contains(line, lpos, pat, plen, icase);
                if (invert) hit = !hit;
                if (hit) {
                    matches++;
                    if (!count_only) {
                        write_all(1, line, lpos);
                        write_all(1, "\n", 1);
                    }
                }
                lpos = 0;
            } else if (lpos < sizeof(line)) {
                line[lpos++] = ch;
            }
        }
    }
    if (lpos > 0) {
        int hit = line_contains(line, lpos, pat, plen, icase);
        if (invert) hit = !hit;
        if (hit) {
            matches++;
            if (!count_only) {
                write_all(1, line, lpos);
                write_all(1, "\n", 1);
            }
        }
    }
    if (count_only) {
        write_u64(1, matches);
    }
    if (opened) sc3(3, fd, 0, 0);
    sys_exit(matches > 0 ? 0 : 1);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call grep_main\n\t"
        "ud2\n\t"
    );
}
