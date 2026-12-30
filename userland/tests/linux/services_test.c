#include <stdint.h>
#include <stddef.h>

#define AF_UNIX           1
#define SOCK_STREAM       1
#define SOL_SOCKET        1
#define SCM_RIGHTS        1
#define DRM_IOCTL_VERSION 0xc0406400UL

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

struct timespec {
    int64_t tv_sec;
    int64_t tv_nsec;
};

struct drm_version {
    int32_t major, minor, patch;
    uint32_t _pad;
    uint64_t name_len, name, date_len, date, desc_len, desc;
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

static void puts_raw(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    sc6(1, 1, (long)(uintptr_t)s, (long)n, 0, 0, 0);
}

static int find_sub(const char *hay, const char *needle) {
    size_t nl = 0;
    while (needle[nl]) nl++;
    for (size_t i = 0; hay[i]; i++) {
        size_t j = 0;
        while (j < nl && hay[i + j] == needle[j]) j++;
        if (j == nl) return 1;
    }
    return 0;
}

static void fill_sockaddr_un(struct sockaddr_un *sa, const char *path) {
    uint8_t *p = (uint8_t *)sa;
    for (size_t i = 0; i < sizeof(*sa); i++) p[i] = 0;
    sa->sun_family = AF_UNIX;
    for (size_t i = 0; path[i] && i + 1 < sizeof(sa->sun_path); i++) {
        sa->sun_path[i] = path[i];
    }
}

static long connect_retry(const char *path) {
    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, path);
    for (int i = 0; i < 25; i++) {
        long fd = sc6(41, AF_UNIX, SOCK_STREAM, 0, 0, 0, 0);
        if (fd < 0) return -1;
        if (sc6(42, fd, (long)(uintptr_t)&addr, sizeof(addr), 0, 0, 0) == 0) {
            return fd;
        }
        sc6(3, fd, 0, 0, 0, 0, 0);
        struct timespec ts = { 0, 5000000 };
        sc6(35, (long)(uintptr_t)&ts, 0, 0, 0, 0, 0);
    }
    return -1;
}

__attribute__((used)) static void services_test_main(void) {
    /* 1. Start seatd and request /dev/dri/card0 via SCM_RIGHTS */
    long spid = sc6(57, 0, 0, 0, 0, 0, 0);
    if (spid < 0) sys_exit(1);
    if (spid == 0) {
        char *argv[2] = { "/bin/seatd.elf", NULL };
        char *envp[2] = { "PATH=/bin", NULL };
        sc6(59, (long)(uintptr_t)"/bin/seatd.elf", (long)(uintptr_t)argv, (long)(uintptr_t)envp, 0, 0, 0);
        sys_exit(127);
    }

    long sfd = connect_retry("/run/seatd.sock");
    if (sfd < 0) sys_exit(2);
    const char open_req[] = "OPEN /dev/dri/card0\n";
    sc6(1, sfd, (long)(uintptr_t)open_req, sizeof(open_req) - 1, 0, 0, 0);

    char rbuf[32] = {0};
    struct iovec iov = { rbuf, sizeof(rbuf) - 1 };
    uint8_t cbuf[32] = {0};
    struct msghdr mh = {0};
    mh.msg_iov = &iov;
    mh.msg_iovlen = 1;
    mh.msg_control = cbuf;
    mh.msg_controllen = sizeof(cbuf);
    if (sc6(47, sfd, (long)(uintptr_t)&mh, 0, 0, 0, 0) < 2) sys_exit(3);
    struct cmsghdr *ch = (struct cmsghdr *)cbuf;
    if (ch->cmsg_level != SOL_SOCKET || ch->cmsg_type != SCM_RIGHTS) sys_exit(4);
    int32_t drm_fd = *(int32_t *)(cbuf + sizeof(struct cmsghdr));
    sc6(3, sfd, 0, 0, 0, 0, 0);

    char dname[32] = {0};
    struct drm_version dv = {0};
    dv.name_len = sizeof(dname);
    dv.name = (uint64_t)(uintptr_t)dname;
    if (sc6(16, drm_fd, (long)DRM_IOCTL_VERSION, (long)(uintptr_t)&dv, 0, 0, 0) != 0 || dname[0] != 'r') {
        sys_exit(5);
    }
    sc6(3, drm_fd, 0, 0, 0, 0, 0);

    sfd = connect_retry("/run/seatd.sock");
    if (sfd >= 0) {
        sc6(1, sfd, (long)(uintptr_t)"SHUTDOWN\n", 9, 0, 0, 0);
        sc6(3, sfd, 0, 0, 0, 0, 0);
    }
    int32_t st = 0;
    sc6(61, spid, (long)(uintptr_t)&st, 0, 0, 0, 0);

    /* 2. Start dbus-daemon, SASL AUTH EXTERNAL, HELLO, REQUEST_NAME, LIST_NAMES */
    long dpid = sc6(57, 0, 0, 0, 0, 0, 0);
    if (dpid < 0) sys_exit(6);
    if (dpid == 0) {
        char *argv[2] = { "/bin/dbus-daemon.elf", NULL };
        char *envp[2] = { "PATH=/bin", NULL };
        sc6(59, (long)(uintptr_t)"/bin/dbus-daemon.elf", (long)(uintptr_t)argv, (long)(uintptr_t)envp, 0, 0, 0);
        sys_exit(127);
    }

    long dfd = connect_retry("/run/dbus/system_bus_socket");
    if (dfd < 0) sys_exit(7);
    char rx[256] = {0};
    const char auth[] = "AUTH EXTERNAL 30\r\n";
    sc6(1, dfd, (long)(uintptr_t)auth, sizeof(auth) - 1, 0, 0, 0);
    if (sc6(0, dfd, (long)(uintptr_t)rx, sizeof(rx) - 1, 0, 0, 0) < 3 || rx[0] != 'O') sys_exit(8);
    sc6(1, dfd, (long)(uintptr_t)"BEGIN\r\n", 7, 0, 0, 0);
    sc6(1, dfd, (long)(uintptr_t)"HELLO\n", 6, 0, 0, 0);
    rx[0] = 0;
    if (sc6(0, dfd, (long)(uintptr_t)rx, sizeof(rx) - 1, 0, 0, 0) < 4 || rx[0] != ':') sys_exit(9);
    const char reqn[] = "REQUEST_NAME org.xfce.SessionManager\n";
    sc6(1, dfd, (long)(uintptr_t)reqn, sizeof(reqn) - 1, 0, 0, 0);
    rx[0] = 0;
    if (sc6(0, dfd, (long)(uintptr_t)rx, sizeof(rx) - 1, 0, 0, 0) < 2 || rx[0] != 'O') sys_exit(10);
    sc6(1, dfd, (long)(uintptr_t)"LIST_NAMES\n", 11, 0, 0, 0);
    for (int i = 0; i < (int)sizeof(rx); i++) rx[i] = 0;
    if (sc6(0, dfd, (long)(uintptr_t)rx, sizeof(rx) - 1, 0, 0, 0) < 5 || !find_sub(rx, "org.xfce.SessionManager")) {
        sys_exit(11);
    }
    sc6(1, dfd, (long)(uintptr_t)"SHUTDOWN\n", 9, 0, 0, 0);
    sc6(3, dfd, 0, 0, 0, 0, 0);
    sc6(61, dpid, (long)(uintptr_t)&st, 0, 0, 0, 0);

    puts_raw("[TEST:seatd-dbus] PASS (seatd-scm_rights+dbus-auth-names)\n");
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call services_test_main\n"
);
