#include <stdint.h>
#include <stddef.h>

#define AF_UNIX     1
#define SOCK_STREAM 1
#define SOL_SOCKET  1
#define SCM_RIGHTS  1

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

static inline long sc6(long nr, long a0, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a3;
    register long r8  __asm__("r8")  = a4;
    register long r9  __asm__("r9")  = a5;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return ret;
}

static __attribute__((noreturn)) void sys_exit(int code) {
    sc6(231, code, 0, 0, 0, 0, 0);
    __builtin_unreachable();
}

static int s_starts(const char *s, const char *p) {
    for (size_t i = 0; p[i]; i++) {
        if (s[i] != p[i]) return 0;
    }
    return 1;
}

static int s_eq(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && b[i]) {
        if (a[i] != b[i]) return 0;
        i++;
    }
    return a[i] == b[i];
}

static void fill_sockaddr_un(struct sockaddr_un *sa, const char *path) {
    uint8_t *p = (uint8_t *)sa;
    for (size_t i = 0; i < sizeof(*sa); i++) p[i] = 0;
    sa->sun_family = AF_UNIX;
    for (size_t i = 0; path[i] && i + 1 < sizeof(sa->sun_path); i++) {
        sa->sun_path[i] = path[i];
    }
}

static void send_fd_ok(long cfd, int32_t dev_fd) {
    char msg[] = "OK\n";
    struct iovec iov = { msg, 3 };
    uint8_t cbuf[24];
    for (size_t i = 0; i < sizeof(cbuf); i++) cbuf[i] = 0;
    struct cmsghdr *ch = (struct cmsghdr *)cbuf;
    ch->cmsg_len = sizeof(struct cmsghdr) + 4;
    ch->cmsg_level = SOL_SOCKET;
    ch->cmsg_type = SCM_RIGHTS;
    *(int32_t *)(cbuf + sizeof(struct cmsghdr)) = dev_fd;

    struct msghdr mh = {0};
    mh.msg_iov = &iov;
    mh.msg_iovlen = 1;
    mh.msg_control = cbuf;
    mh.msg_controllen = sizeof(cbuf);
    sc6(46, cfd, (long)(uintptr_t)&mh, 0, 0, 0, 0);
}

__attribute__((used)) static void seatd_main(void) {
    const char sock_path[] = "/run/seatd.sock";
    sc6(87, (long)(uintptr_t)sock_path, 0, 0, 0, 0, 0);

    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, sock_path);

    long sfd = sc6(41, AF_UNIX, SOCK_STREAM, 0, 0, 0, 0);
    if (sfd < 0) sys_exit(1);
    if (sc6(49, sfd, (long)(uintptr_t)&addr, sizeof(addr), 0, 0, 0) != 0) sys_exit(2);
    if (sc6(50, sfd, 8, 0, 0, 0, 0) != 0) sys_exit(3);

    int running = 1;
    while (running) {
        long cfd = sc6(288, sfd, 0, 0, 0, 0, 0);
        if (cfd < 0) continue;

        char req[128];
        long n = sc6(0, cfd, (long)(uintptr_t)req, sizeof(req) - 1, 0, 0, 0);
        if (n <= 0) {
            sc6(3, cfd, 0, 0, 0, 0, 0);
            continue;
        }
        req[n] = '\0';
        while (n > 0 && (req[n - 1] == '\n' || req[n - 1] == '\r')) req[--n] = '\0';

        if (s_starts(req, "OPEN ")) {
            const char *path = req + 5;
            long dfd = sc6(257, -100, (long)(uintptr_t)path, 2 /* O_RDWR */, 0, 0, 0);
            if (dfd >= 0) {
                send_fd_ok(cfd, (int32_t)dfd);
                sc6(3, dfd, 0, 0, 0, 0, 0);
            } else {
                sc6(1, cfd, (long)(uintptr_t)"ERR\n", 4, 0, 0, 0);
            }
        } else if (s_eq(req, "SHUTDOWN")) {
            sc6(1, cfd, (long)(uintptr_t)"BYE\n", 4, 0, 0, 0);
            running = 0;
        } else {
            sc6(1, cfd, (long)(uintptr_t)"ERR\n", 4, 0, 0, 0);
        }
        sc6(3, cfd, 0, 0, 0, 0, 0);
    }

    sc6(3, sfd, 0, 0, 0, 0, 0);
    sc6(87, (long)(uintptr_t)sock_path, 0, 0, 0, 0, 0);
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call seatd_main\n"
);
