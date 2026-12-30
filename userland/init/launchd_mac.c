#include <stdint.h>
#include <stddef.h>

#define BSD_SYSCALL(nr) (0x2000000ULL | (uint64_t)(nr))

typedef struct {
    uint64_t rax;
    uint64_t rdx;
    int      err;
} darwin_ret_t;

static inline darwin_ret_t bsd_call4(uint64_t nr, uint64_t a0, uint64_t a1, uint64_t a2, uint64_t a3) {
    darwin_ret_t out;
    uint8_t cf = 0;
    register uint64_t r10 __asm__("r10") = a3;
    __asm__ volatile (
        "syscall\n\t"
        "setc %2"
        : "=a"(out.rax), "=d"(out.rdx), "=r"(cf)
        : "a"(BSD_SYSCALL(nr)), "D"(a0), "S"(a1), "d"(a2), "r"(r10)
        : "rcx", "r11", "memory"
    );
    out.err = (int)cf;
    return out;
}

static __attribute__((noreturn)) void bsd_exit(int code) {
    bsd_call4(1, (uint64_t)code, 0, 0, 0);
    __builtin_unreachable();
}

static size_t s_len(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static void puts_raw(const char *s) {
    bsd_call4(4, 1, (uint64_t)(uintptr_t)s, s_len(s), 0);
}

static int find_sub(const char *hay, const char *needle) {
    size_t nl = s_len(needle);
    for (size_t i = 0; hay[i]; i++) {
        size_t j = 0;
        while (j < nl && hay[i + j] == needle[j]) j++;
        if (j == nl) return (int)i;
    }
    return -1;
}

static int extract_xml_string_after_key(const char *xml, const char *key, char *out, size_t cap) {
    int kpos = find_sub(xml, key);
    if (kpos < 0) return 0;
    const char *p = xml + kpos + s_len(key);
    int spos = find_sub(p, "<string>");
    if (spos < 0) return 0;
    p += spos + 8;
    size_t i = 0;
    while (p[i] && p[i] != '<' && i + 1 < cap) {
        out[i] = p[i];
        i++;
    }
    out[i] = '\0';
    return i > 0;
}

__attribute__((used)) static void launchd_main(uint64_t *initial_sp) {
    (void)initial_sp;
    darwin_ret_t fd_r = bsd_call4(5, (uint64_t)(uintptr_t)"/Library/LaunchDaemons/com.roket.agent.plist", 0, 0, 0);
    if (fd_r.err) {
        puts_raw("launchd: plist not found\n");
        bsd_exit(1);
    }
    char xml[512];
    darwin_ret_t nr = bsd_call4(3, fd_r.rax, (uint64_t)(uintptr_t)xml, sizeof(xml) - 1, 0);
    bsd_call4(6, fd_r.rax, 0, 0, 0);
    if (nr.err || nr.rax == 0) {
        puts_raw("launchd: empty plist\n");
        bsd_exit(2);
    }
    xml[nr.rax] = '\0';

    char label[64];
    char prog[128];
    if (!extract_xml_string_after_key(xml, "<key>Label</key>", label, sizeof(label))) {
        puts_raw("launchd: missing Label\n");
        bsd_exit(3);
    }
    (void)extract_xml_string_after_key(xml, "<key>ProgramArguments</key>", prog, sizeof(prog));

    puts_raw("PID\tStatus\tLabel\n-\t0\t");
    puts_raw(label);
    puts_raw("\n");
    bsd_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call launchd_main\n\t"
        "ud2\n\t"
    );
}
