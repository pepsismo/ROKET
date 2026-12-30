#include <stdint.h>
#include <stddef.h>

#define AF_UNIX     1
#define SOCK_STREAM 1
#define SOL_SOCKET  1
#define SCM_RIGHTS  1
#define PROT_READ   1
#define PROT_WRITE  2
#define MAP_SHARED  1

struct sockaddr_un {
    uint16_t sun_family;
    char     sun_path[108];
};

struct iovec {
    void  *iov_base;
    size_t iov_len;
};

struct msghdr {
    void         *msg_name;
    uint32_t      msg_namelen;
    uint32_t      _pad0;
    struct iovec *msg_iov;
    size_t        msg_iovlen;
    void         *msg_control;
    size_t        msg_controllen;
    int32_t       msg_flags;
    uint32_t      _pad1;
};

struct cmsghdr {
    size_t  cmsg_len;
    int32_t cmsg_level;
    int32_t cmsg_type;
};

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

static void puts_raw(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    sc3(1, 1, (long)(uintptr_t)s, (long)n);
}

static void fill_sockaddr_un(struct sockaddr_un *sa, const char *path) {
    uint8_t *p = (uint8_t *)sa;
    for (size_t i = 0; i < sizeof(*sa); i++) p[i] = 0;
    sa->sun_family = AF_UNIX;
    for (size_t i = 0; path[i] && i + 1 < sizeof(sa->sun_path); i++) {
        sa->sun_path[i] = path[i];
    }
}

static int eq_n(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        if (a[i] != b[i]) return 0;
    }
    return 1;
}

__attribute__((used)) static void ipc_main(void) {
    /* 1. socketpair */
    int32_t sv[2] = { -1, -1 };
    if (sc6(53, AF_UNIX, SOCK_STREAM, 0, (long)(uintptr_t)sv, 0, 0) != 0) sys_exit(1);
    const char pmsg[] = "pair-ok";
    if (sc3(1, sv[0], (long)(uintptr_t)pmsg, 7) != 7) sys_exit(2);
    char pbuf[16];
    if (sc3(0, sv[1], (long)(uintptr_t)pbuf, sizeof(pbuf)) != 7 || !eq_n(pbuf, "pair-ok", 7)) {
        sys_exit(3);
    }
    sc3(3, sv[0], 0, 0);
    sc3(3, sv[1], 0, 0);

    /* 2. memfd_create + ftruncate + mmap(MAP_SHARED) */
    long mfd = sc3(319, (long)(uintptr_t)"wl_shm", 1 /* MFD_CLOEXEC */, 0);
    if (mfd < 0) sys_exit(4);
    if (sc3(77, mfd, 4096, 0) != 0) sys_exit(5);
    long c_map = sc6(9, 0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, mfd, 0);
    if (c_map < 0 && c_map > -4096) sys_exit(6);
    volatile uint32_t *c_words = (volatile uint32_t *)(uintptr_t)c_map;
    c_words[0] = 0xCAFEBABEu;

    /* 3. Named AF_UNIX server + forked client passing memfd via SCM_RIGHTS */
    const char sock_path[] = "/tmp/roket-ipc.sock";
    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, sock_path);

    long sfd = sc3(41, AF_UNIX, SOCK_STREAM, 0);
    if (sfd < 0) sys_exit(7);
    if (sc3(49, sfd, (long)(uintptr_t)&addr, sizeof(addr)) != 0) sys_exit(8);
    if (sc3(50, sfd, 4, 0) != 0) sys_exit(9);

    long pid = sc3(57, 0, 0, 0);
    if (pid < 0) sys_exit(10);
    if (pid == 0) {
        sc3(3, sfd, 0, 0);
        long cfd = sc3(41, AF_UNIX, SOCK_STREAM, 0);
        if (cfd < 0) sys_exit(20);
        if (sc3(42, cfd, (long)(uintptr_t)&addr, sizeof(addr)) != 0) sys_exit(21);

        char payload[] = "hello-shm";
        struct iovec iov = { payload, 9 };
        uint8_t cbuf[24];
        for (size_t i = 0; i < sizeof(cbuf); i++) cbuf[i] = 0;
        struct cmsghdr *ch = (struct cmsghdr *)cbuf;
        ch->cmsg_len = sizeof(struct cmsghdr) + 4;
        ch->cmsg_level = SOL_SOCKET;
        ch->cmsg_type = SCM_RIGHTS;
        *(int32_t *)(cbuf + sizeof(struct cmsghdr)) = (int32_t)mfd;

        struct msghdr mh = {0};
        mh.msg_iov = &iov;
        mh.msg_iovlen = 1;
        mh.msg_control = cbuf;
        mh.msg_controllen = 24;
        if (sc3(46, cfd, (long)(uintptr_t)&mh, 0) != 9) sys_exit(22);

        char ack[8];
        if (sc3(0, cfd, (long)(uintptr_t)ack, sizeof(ack)) != 3 || !eq_n(ack, "ack", 3)) {
            sys_exit(23);
        }
        /* Verify zero-copy update written by server into the shared memfd page! */
        if (c_words[0] != 0x1337C0DEu) sys_exit(24);
        sc3(3, cfd, 0, 0);
        sc3(3, mfd, 0, 0);
        sys_exit(0);
    }

    long afd = sc6(288, sfd, 0, 0, 0, 0, 0);
    if (afd < 0) sys_exit(11);

    char rbuf[32];
    struct iovec riov = { rbuf, sizeof(rbuf) };
    uint8_t rctrl[32];
    for (size_t i = 0; i < sizeof(rctrl); i++) rctrl[i] = 0;
    struct msghdr rmh = {0};
    rmh.msg_iov = &riov;
    rmh.msg_iovlen = 1;
    rmh.msg_control = rctrl;
    rmh.msg_controllen = sizeof(rctrl);

    long got = sc3(47, afd, (long)(uintptr_t)&rmh, 0);
    if (got != 9 || !eq_n(rbuf, "hello-shm", 9)) sys_exit(12);
    if (rmh.msg_controllen < sizeof(struct cmsghdr) + 4) sys_exit(13);
    struct cmsghdr *rch = (struct cmsghdr *)rctrl;
    if (rch->cmsg_level != SOL_SOCKET || rch->cmsg_type != SCM_RIGHTS) sys_exit(14);
    int32_t recv_fd = *(int32_t *)(rctrl + sizeof(struct cmsghdr));
    if (recv_fd < 0) sys_exit(15);

    long s_map = sc6(9, 0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, recv_fd, 0);
    if (s_map < 0 && s_map > -4096) sys_exit(16);
    volatile uint32_t *s_words = (volatile uint32_t *)(uintptr_t)s_map;
    if (s_words[0] != 0xCAFEBABEu) sys_exit(17);
    s_words[0] = 0x1337C0DEu;

    if (sc3(1, afd, (long)(uintptr_t)"ack", 3) != 3) sys_exit(18);
    int32_t wstatus = -1;
    if (sc6(61, pid, (long)(uintptr_t)&wstatus, 0, 0, 0, 0) != pid) sys_exit(19);
    if (((wstatus >> 8) & 0xFF) != 0) sys_exit(25);

    sc3(3, recv_fd, 0, 0);
    sc3(3, afd, 0, 0);
    sc3(3, sfd, 0, 0);
    sc3(3, mfd, 0, 0);

    puts_raw("[TEST:linux-ipc] PASS (af_unix+socketpair+memfd_create+scm_rights+mmap-shared-zero-copy)\n");
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call ipc_main\n"
);
