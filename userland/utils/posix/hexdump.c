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

static uint64_t parse_u64(const char *s) {
    uint64_t v = 0;
    while (*s >= '0' && *s <= '9') {
        v = v * 10 + (uint64_t)(*s - '0');
        s++;
    }
    return v;
}

static const char HEX[] = "0123456789abcdef";

__attribute__((used)) static void hexdump_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    char **argv = (char **)(sp + 1);

    uint64_t max_bytes = 256;
    uint64_t i = 1;
    if (i < argc && argv[i][0] == '-' && argv[i][1] == 'n' && argv[i][2] == '\0') {
        if (i + 1 < argc) {
            max_bytes = parse_u64(argv[i + 1]);
            i += 2;
        }
    }

    int fd = 0;
    int opened = 0;
    if (i < argc) {
        long r = sc6(257, -100, (long)(uintptr_t)argv[i], 0, 0, 0, 0);
        if (r < 0) {
            const char msg[] = "hexdump: cannot open file\n";
            write_all(2, msg, sizeof(msg) - 1);
            sys_exit(1);
        }
        fd = (int)r;
        opened = 1;
    }

    uint8_t row[16];
    uint64_t offset = 0;
    while (offset < max_bytes) {
        size_t want = (size_t)((max_bytes - offset) < 16 ? (max_bytes - offset) : 16);
        size_t got = 0;
        while (got < want) {
            long n = sc3(0, fd, (long)(uintptr_t)(row + got), (long)(want - got));
            if (n <= 0) break;
            got += (size_t)n;
        }
        if (got == 0) break;

        char line[80];
        size_t p = 0;
        for (int s = 28; s >= 0; s -= 4) {
            line[p++] = HEX[(offset >> s) & 0xF];
        }
        line[p++] = ' ';
        line[p++] = ' ';
        for (size_t k = 0; k < 16; k++) {
            if (k < got) {
                line[p++] = HEX[(row[k] >> 4) & 0xF];
                line[p++] = HEX[row[k] & 0xF];
                line[p++] = ' ';
            } else {
                line[p++] = ' ';
                line[p++] = ' ';
                line[p++] = ' ';
            }
            if (k == 7) line[p++] = ' ';
        }
        line[p++] = ' ';
        line[p++] = '|';
        for (size_t k = 0; k < got; k++) {
            uint8_t b = row[k];
            line[p++] = (b >= 32 && b < 127) ? (char)b : '.';
        }
        line[p++] = '|';
        line[p++] = '\n';
        write_all(1, line, p);
        offset += got;
        if (got < want) break;
    }

    if (opened) sc3(3, fd, 0, 0);
    sys_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call hexdump_main\n\t"
        "ud2\n\t"
    );
}
