#include <stdint.h>
#include <stddef.h>

struct sockaddr_in {
    uint16_t sin_family;
    uint16_t sin_port;
    uint8_t  sin_addr[4];
    uint8_t  pad[8];
};

static inline long syscall2(long nr, long a0, long a1) {
    long ret;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1) : "rcx", "r11", "memory");
    return ret;
}

static inline long syscall3(long nr, long a0, long a1, long a2) {
    long ret;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2) : "rcx", "r11", "memory");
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
    syscall3(60, code, 0, 0);
    __builtin_unreachable();
}

static size_t c_strlen(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static void puts_raw(const char *s) {
    syscall3(1, 1, (long)(uintptr_t)s, (long)c_strlen(s));
}

static int ip_eq(const uint8_t *a, uint8_t b0, uint8_t b1, uint8_t b2, uint8_t b3) {
    return a[0] == b0 && a[1] == b1 && a[2] == b2 && a[3] == b3;
}

static int contains(const char *hay, size_t len, const char *needle) {
    size_t nl = c_strlen(needle);
    if (nl == 0 || nl > len) return 0;
    for (size_t i = 0; i + nl <= len; i++) {
        int ok = 1;
        for (size_t j = 0; j < nl; j++) {
            if (hay[i + j] != needle[j]) { ok = 0; break; }
        }
        if (ok) return 1;
    }
    return 0;
}

__attribute__((used)) static int run_net_opts_tests(void) {
    struct sockaddr_in sa;
    uint32_t len;

    /* 1. UDP socket: unbound local addr, connectionless peer, bind, getsockname errors */
    long u = syscall3(41, 2, 2, 0); /* AF_INET, SOCK_DGRAM, IPPROTO_IP */
    if (u < 3) return 1;

    len = sizeof(sa);
    if (syscall3(51, u, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != 0) return 2;
    if (sa.sin_family != 2 || sa.sin_port != 0 || !ip_eq(sa.sin_addr, 0, 0, 0, 0) || len != 16) return 3;

    len = sizeof(sa);
    if (syscall3(52, u, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != 0) return 4;
    if (sa.sin_port != 0 || !ip_eq(sa.sin_addr, 0, 0, 0, 0)) return 5;

    sa.sin_family = 2;
    sa.sin_port = (uint16_t)__builtin_bswap16(0xF1F2);
    sa.sin_addr[0] = 10; sa.sin_addr[1] = 0; sa.sin_addr[2] = 2; sa.sin_addr[3] = 15;
    for (int i = 0; i < 8; i++) sa.pad[i] = 0;
    if (syscall3(49, u, (long)(uintptr_t)&sa, 16) != 0) return 6;

    len = sizeof(sa);
    if (syscall3(51, u, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != 0) return 7;
    if (sa.sin_port != (uint16_t)__builtin_bswap16(0xF1F2) || !ip_eq(sa.sin_addr, 10, 0, 2, 15) || len != 16) return 8;

    uint32_t small = 8;
    if (syscall3(51, u, (long)(uintptr_t)&sa, (long)(uintptr_t)&small) != -22) return 9;   /* EINVAL */
    len = sizeof(sa);
    if (syscall3(51, u, 0, (long)(uintptr_t)&len) != -22) return 10;
    if (syscall3(51, 9999, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != -9) return 11;  /* EBADF */
    if (syscall2(48, 9999, 1) != -9) return 12;                                            /* EBADF */
    if (syscall2(48, u, 7) != -22) return 13;                                              /* EINVAL */
    if (syscall2(48, u, 0) != 0) return 14;                                                /* SHUT_RD */

    /* 2. TCP socket: ENOTCONN before connect, local/peer addresses after connect */
    long t = syscall3(41, 2, 1, 6); /* AF_INET, SOCK_STREAM, IPPROTO_TCP */
    if (t < 3) return 15;

    len = sizeof(sa);
    if (syscall3(52, t, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != -107) return 16;   /* ENOTCONN */

    sa.sin_family = 2;
    sa.sin_port = (uint16_t)__builtin_bswap16(80);
    sa.sin_addr[0] = 10; sa.sin_addr[1] = 0; sa.sin_addr[2] = 2; sa.sin_addr[3] = 100;
    if (syscall3(42, t, (long)(uintptr_t)&sa, 16) != 0) return 17; /* connect */

    len = sizeof(sa);
    if (syscall3(51, t, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != 0) return 18;
    uint16_t lport = __builtin_bswap16(sa.sin_port);
    if (!ip_eq(sa.sin_addr, 10, 0, 2, 15) || lport < 45000) return 19;

    len = sizeof(sa);
    if (syscall3(52, t, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != 0) return 20;
    if (!ip_eq(sa.sin_addr, 10, 0, 2, 100) || __builtin_bswap16(sa.sin_port) != 80) return 21;

    if (syscall2(48, t, 7) != -22) return 22;
    const char req[] = "GET / HTTP/1.0\r\n\r\n";
    if (syscall6(44, t, (long)(uintptr_t)req, sizeof(req) - 1, 0, 0, 0) != (long)(sizeof(req) - 1)) return 23;
    if (syscall2(48, t, 1) != 0) return 24; /* SHUT_WR -> FIN */
    if (syscall3(1, t, (long)(uintptr_t)"x", 1) != -32) return 25; /* EPIPE */

    char rx[256];
    size_t got = 0;
    while (got < sizeof(rx)) {
        long n = syscall6(45, t, (long)(uintptr_t)(rx + got), sizeof(rx) - got, 0, 0, 0);
        if (n <= 0) break;
        got += (size_t)n;
        if (contains(rx, got, "roket-tcp-http-ok")) break;
    }
    if (!contains(rx, got, "HTTP/1.0 200 OK") || !contains(rx, got, "roket-tcp-http-ok")) return 26;
    if (syscall2(3, t, 0) != 0) return 27;

    if (syscall2(3, u, 0) != 0) return 28;
    puts_raw("[TEST:linux-net-opts] PASS (getsockname+getpeername+shutdown+ENOTCONN+EINVAL)\n");
    return 0;
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "andq $-16, %%rsp\n\t"
        "call run_net_opts_tests\n\t"
        "movq %%rax, %%rdi\n\t"
        "movl $60, %%eax\n\t"
        "syscall\n\t"
        "ud2\n\t"
        :
        :
        : "rdi", "rax", "memory"
    );
}
