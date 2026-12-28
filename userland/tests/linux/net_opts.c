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

static inline long syscall4(long nr, long a0, long a1, long a2, long a3) {
    long ret;
    register long r10 __asm__("r10") = a3;
    __asm__ volatile (
        "syscall"
        : "=a"(ret)
        : "a"(nr), "D"(a0), "S"(a1), "d"(a2), "r"(r10)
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

    /* 3. Passive TCP Server: listen(50) + accept4(288) serving BOTH a Linux client AND a Windows PE32+ Winsock2 client over 127.0.0.1:9090! */
    long srv = syscall3(41, 2, 1, 6);
    if (srv < 3) return 29;
    len = sizeof(sa);
    if (syscall3(43, srv, (long)(uintptr_t)&sa, (long)(uintptr_t)&len) != -22) return 30; /* EINVAL before listen */

    struct sockaddr_in laddr = { 2, (uint16_t)__builtin_bswap16(9090), {127, 0, 0, 1}, {0} };
    if (syscall3(49, srv, (long)(uintptr_t)&laddr, 16) != 0) return 31;
    if (syscall2(50, srv, 4) != 0) return 32; /* listen(srv, 4) */

    /* Non-blocking accept4 on empty queue -> -EAGAIN (-11) */
    if (syscall3(72, srv, 4 /* F_SETFL */, 0x800 /* O_NONBLOCK */) != 0) return 33;
    len = sizeof(sa);
    if (syscall4(288, srv, (long)(uintptr_t)&sa, (long)(uintptr_t)&len, 0x80800 /* SOCK_CLOEXEC|SOCK_NONBLOCK */) != -11) return 34;
    if (syscall3(72, srv, 4 /* F_SETFL */, 0) != 0) return 35;

    /* Client 1: forked Linux TCP client connecting to 127.0.0.1:9090 */
    long cpid1 = syscall2(57, 0, 0);
    if (cpid1 < 0) return 36;
    if (cpid1 == 0) {
        syscall2(3, srv, 0);
        long cli = syscall3(41, 2, 1, 6);
        if (cli < 0) sys_exit(1);
        if (syscall3(42, cli, (long)(uintptr_t)&laddr, 16) != 0) sys_exit(2);
        if (syscall3(1, cli, (long)(uintptr_t)"linux-syn", 9) != 9) sys_exit(3);
        char crx[32] = {0};
        if (syscall3(0, cli, (long)(uintptr_t)crx, sizeof(crx)) != 10) sys_exit(4);
        if (!contains(crx, 10, "linux-pong")) sys_exit(5);
        syscall2(3, cli, 0);
        sys_exit(0);
    }

    len = sizeof(sa);
    long cfd1 = syscall4(288, srv, (long)(uintptr_t)&sa, (long)(uintptr_t)&len, 0x80000 /* SOCK_CLOEXEC */);
    if (cfd1 < 0 || !ip_eq(sa.sin_addr, 127, 0, 0, 1) || len != 16) return 37;
    if (syscall3(72, cfd1, 1 /* F_GETFD */, 0) != 1 /* FD_CLOEXEC */) return 38;
    char sbuf1[32] = {0};
    if (syscall3(0, cfd1, (long)(uintptr_t)sbuf1, sizeof(sbuf1)) != 9 || !contains(sbuf1, 9, "linux-syn")) return 39;
    if (syscall3(1, cfd1, (long)(uintptr_t)"linux-pong", 10) != 10) return 40;
    syscall2(3, cfd1, 0);
    int wst1 = -1;
    if (syscall3(61, cpid1, (long)(uintptr_t)&wst1, 0) != cpid1 || ((wst1 >> 8) & 0xFF) != 0) return 41;

    /* Client 2: cross-ABI Windows PE32+ Winsock2 client (`/c/Windows/System32/win_net.exe --client-9090`)! */
    long cpid2 = syscall2(57, 0, 0);
    if (cpid2 < 0) return 42;
    if (cpid2 == 0) {
        syscall2(3, srv, 0);
        const char *wargv[3] = { "/c/Windows/System32/win_net.exe", "--client-9090", NULL };
        syscall3(59, (long)(uintptr_t)wargv[0], (long)(uintptr_t)wargv, 0);
        sys_exit(99);
    }

    len = sizeof(sa);
    long cfd2 = syscall3(43, srv, (long)(uintptr_t)&sa, (long)(uintptr_t)&len);
    if (cfd2 < 0 || !ip_eq(sa.sin_addr, 127, 0, 0, 1)) return 43;
    char sbuf2[32] = {0};
    long rn2 = syscall3(0, cfd2, (long)(uintptr_t)sbuf2, sizeof(sbuf2));
    if (rn2 != 18 || !contains(sbuf2, 18, "win32-to-linux-tcp")) return 44;
    const char srep2[] = "roket-cross-abi-tcp-ok";
    if (syscall3(1, cfd2, (long)(uintptr_t)srep2, sizeof(srep2) - 1) != (long)(sizeof(srep2) - 1)) return 45;
    syscall2(3, cfd2, 0);
    int wst2 = -1;
    if (syscall3(61, cpid2, (long)(uintptr_t)&wst2, 0) != cpid2 || ((wst2 >> 8) & 0xFF) != 0) return 46;

    syscall2(3, srv, 0);

    /* 5. Fase 4: eventfd2(290) + epoll_create1(291) + epoll_ctl(233, EPOLLET) + epoll_wait(232) + select(23)! */
    long efd = syscall2(290, 0, 0x80800 /* EFD_CLOEXEC | EFD_NONBLOCK */);
    if (efd < 3) return 47;
    uint64_t ev_val = 0;
    if (syscall3(0, efd, (long)(uintptr_t)&ev_val, 8) != -11 /* -EAGAIN */) return 48;

    long epfd = syscall2(291, 0x80000 /* EPOLL_CLOEXEC */, 0);
    if (epfd < 3) return 49;
    uint8_t ep_ev[12] = {0}; /* packed 12-byte epoll_event: u32 events@0, u64 data@4 */
    uint32_t want_ev = 0x80000001U; /* EPOLLIN | EPOLLET */
    uint64_t tag_data = 0xCAFEBABE12345678ULL;
    for (int i = 0; i < 4; i++) ep_ev[i] = (uint8_t)((want_ev >> (i * 8)) & 0xFF);
    for (int i = 0; i < 8; i++) ep_ev[4 + i] = (uint8_t)((tag_data >> (i * 8)) & 0xFF);
    if (syscall4(233, epfd, 1 /* EPOLL_CTL_ADD */, efd, (long)(uintptr_t)ep_ev) != 0) return 50;

    uint8_t out_ev[12] = {0};
    if (syscall4(232, epfd, (long)(uintptr_t)out_ev, 1, 0) != 0) return 51; /* non-blocking -> 0 ready */

    uint64_t add_v = 7;
    if (syscall3(1, efd, (long)(uintptr_t)&add_v, 8) != 8) return 52;
    if (syscall4(232, epfd, (long)(uintptr_t)out_ev, 1, 50) != 1) return 53;
    uint32_t got_mask = (uint32_t)out_ev[0] | ((uint32_t)out_ev[1] << 8) | ((uint32_t)out_ev[2] << 16) | ((uint32_t)out_ev[3] << 24);
    uint64_t got_data = 0;
    for (int i = 0; i < 8; i++) got_data |= ((uint64_t)out_ev[4 + i] << (i * 8));
    if ((got_mask & 1U) == 0 || got_data != tag_data) return 54;
    /* EPOLLET edge-triggered: second epoll_wait without new write or drain must return 0! */
    if (syscall4(232, epfd, (long)(uintptr_t)out_ev, 1, 0) != 0) return 55;

    /* select(23) on efd: still readable (count == 7)! */
    uint64_t rfds[2] = { 0, 0 };
    rfds[efd / 64] |= (1ULL << (efd % 64));
    int64_t tv[2] = { 0, 0 };
    if (syscall6(23, efd + 1, (long)(uintptr_t)rfds, 0, 0, (long)(uintptr_t)tv, 0) != 1) return 56;
    if ((rfds[efd / 64] & (1ULL << (efd % 64))) == 0) return 57;

    if (syscall3(0, efd, (long)(uintptr_t)&ev_val, 8) != 8 || ev_val != 7) return 58;
    if (syscall4(233, epfd, 2 /* EPOLL_CTL_DEL */, efd, 0) != 0) return 59;
    syscall2(3, epfd, 0);
    syscall2(3, efd, 0);

    puts_raw("[TEST:linux-net-opts] PASS (listen+accept4+loopback+cross-abi-win32-tcp+epoll+eventfd+select+getsockname+shutdown)\n");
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
