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

__attribute__((used)) static void head_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    char **argv = (char **)(sp + 1);

    uint64_t max_lines = 10;
    uint64_t i = 1;
    if (i < argc && argv[i][0] == '-' && argv[i][1] == 'n' && argv[i][2] == '\0') {
        if (i + 1 < argc) {
            max_lines = parse_u64(argv[i + 1]);
            i += 2;
        }
    }

    int fd = 0;
    int opened = 0;
    if (i < argc) {
        long r = sc6(257, -100, (long)(uintptr_t)argv[i], 0, 0, 0, 0);
        if (r < 0) {
            const char msg[] = "head: cannot open file\n";
            write_all(2, msg, sizeof(msg) - 1);
            sys_exit(1);
        }
        fd = (int)r;
        opened = 1;
    }

    char buf[512];
    uint64_t emitted = 0;
    while (emitted < max_lines) {
        long n = sc3(0, fd, (long)(uintptr_t)buf, sizeof(buf));
        if (n <= 0) break;
        long start = 0;
        for (long j = 0; j < n; j++) {
            if (buf[j] == '\n') {
                write_all(1, buf + start, (size_t)(j - start + 1));
                start = j + 1;
                emitted++;
                if (emitted >= max_lines) break;
            }
        }
        if (emitted < max_lines && start < n) {
            write_all(1, buf + start, (size_t)(n - start));
        }
    }

    if (opened) sc3(3, fd, 0, 0);
    sys_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call head_main\n\t"
        "ud2\n\t"
    );
}
