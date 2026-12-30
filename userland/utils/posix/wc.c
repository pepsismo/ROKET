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

static void write_all(int fd, const char *buf, size_t n) {
    size_t off = 0;
    while (off < n) {
        long w = sc3(1, fd, (long)(uintptr_t)(buf + off), (long)(n - off));
        if (w <= 0) break;
        off += (size_t)w;
    }
}

static size_t fmt_u64(char *out, uint64_t v) {
    char tmp[24];
    size_t i = 0;
    if (v == 0) {
        out[0] = '0';
        return 1;
    }
    while (v > 0) {
        tmp[i++] = (char)('0' + (v % 10));
        v /= 10;
    }
    for (size_t k = 0; k < i; k++) out[k] = tmp[i - 1 - k];
    return i;
}

static size_t s_len(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static int is_space(char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

__attribute__((used)) static void wc_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    char **argv = (char **)(sp + 1);

    int only_l = 0, only_w = 0, only_c = 0;
    uint64_t i = 1;
    while (i < argc && argv[i][0] == '-' && argv[i][1] != '\0') {
        for (size_t k = 1; argv[i][k]; k++) {
            if (argv[i][k] == 'l') only_l = 1;
            else if (argv[i][k] == 'w') only_w = 1;
            else if (argv[i][k] == 'c') only_c = 1;
        }
        i++;
    }
    int show_all = (!only_l && !only_w && !only_c);

    int fd = 0;
    int opened = 0;
    const char *fname = NULL;
    if (i < argc) {
        fname = argv[i];
        long r = sc6(257, -100, (long)(uintptr_t)fname, 0, 0, 0, 0);
        if (r < 0) {
            const char msg[] = "wc: cannot open file\n";
            write_all(2, msg, sizeof(msg) - 1);
            sys_exit(1);
        }
        fd = (int)r;
        opened = 1;
    }

    char buf[512];
    uint64_t lines = 0, words = 0, bytes = 0;
    int in_word = 0;
    for (;;) {
        long n = sc3(0, fd, (long)(uintptr_t)buf, sizeof(buf));
        if (n <= 0) break;
        bytes += (uint64_t)n;
        for (long j = 0; j < n; j++) {
            char c = buf[j];
            if (c == '\n') lines++;
            if (is_space(c)) {
                in_word = 0;
            } else if (!in_word) {
                in_word = 1;
                words++;
            }
        }
    }
    if (opened) sc3(3, fd, 0, 0);

    char out[160];
    size_t pos = 0;
    if (show_all || only_l) {
        pos += fmt_u64(out + pos, lines);
        out[pos++] = ' ';
    }
    if (show_all || only_w) {
        pos += fmt_u64(out + pos, words);
        out[pos++] = ' ';
    }
    if (show_all || only_c) {
        pos += fmt_u64(out + pos, bytes);
        out[pos++] = ' ';
    }
    if (pos > 0 && out[pos - 1] == ' ') pos--;
    if (fname) {
        out[pos++] = ' ';
        size_t fl = s_len(fname);
        if (fl > 64) fl = 64;
        for (size_t k = 0; k < fl; k++) out[pos++] = fname[k];
    }
    out[pos++] = '\n';
    write_all(1, out, pos);
    sys_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call wc_main\n\t"
        "ud2\n\t"
    );
}
