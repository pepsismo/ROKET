#include <stdint.h>
#include <stddef.h>

#define CLOCK_MONOTONIC        1
#define TFD_CLOEXEC            0x80000
#define TFD_NONBLOCK           0x800
#define IN_CLOEXEC             0x80000
#define IN_NONBLOCK            0x800
#define IN_MODIFY              0x2
#define IN_CREATE              0x100
#define IN_DELETE              0x200
#define EPOLL_CTL_ADD          1
#define EPOLLIN                1
#define FUTEX_REQUEUE          3
#define FUTEX_CMP_REQUEUE      4
#define FUTEX_WAIT_BITSET      9
#define FUTEX_WAKE_BITSET      10
#define FUTEX_BITSET_MATCH_ANY 0xFFFFFFFFu

struct timespec {
    int64_t tv_sec;
    int64_t tv_nsec;
};

struct itimerspec {
    struct timespec it_interval;
    struct timespec it_value;
};

struct __attribute__((packed)) epoll_event {
    uint32_t events;
    uint64_t data;
};

struct inotify_event {
    int32_t  wd;
    uint32_t mask;
    uint32_t cookie;
    uint32_t len;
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

__attribute__((used)) static void gui_ipc_main(void) {
    /* 1. timerfd_create + timerfd_settime(20ms) + epoll_wait + read + timerfd_gettime */
    long tfd = sc6(283, CLOCK_MONOTONIC, TFD_CLOEXEC, 0, 0, 0, 0);
    if (tfd < 0) sys_exit(1);

    struct itimerspec its = { {0, 0}, {0, 20000000} };
    if (sc6(286, tfd, 0, (long)(uintptr_t)&its, 0, 0, 0) != 0) sys_exit(2);

    struct itimerspec cur = { {0, 0}, {0, 0} };
    if (sc6(287, tfd, (long)(uintptr_t)&cur, 0, 0, 0, 0) != 0) sys_exit(3);

    long ep = sc6(291, 0x80000, 0, 0, 0, 0, 0);
    if (ep < 0) sys_exit(4);
    struct epoll_event ev = { EPOLLIN, 0x11223344ULL };
    if (sc6(233, ep, EPOLL_CTL_ADD, tfd, (long)(uintptr_t)&ev, 0, 0) != 0) sys_exit(5);

    struct epoll_event out[2];
    long nf = sc6(232, ep, (long)(uintptr_t)out, 2, 500, 0, 0);
    if (nf != 1 || out[0].data != 0x11223344ULL) sys_exit(6);

    uint64_t exp = 0;
    if (sc6(0, tfd, (long)(uintptr_t)&exp, 8, 0, 0, 0) != 8 || exp < 1) sys_exit(7);
    sc6(3, ep, 0, 0, 0, 0, 0);
    sc6(3, tfd, 0, 0, 0, 0, 0);

    /* 2. inotify_init1 + inotify_add_watch("/tmp") + create/delete + epoll_wait + read */
    long infd = sc6(294, IN_CLOEXEC | IN_NONBLOCK, 0, 0, 0, 0, 0);
    if (infd < 0) sys_exit(8);
    long wd = sc6(254, infd, (long)(uintptr_t)"/tmp", IN_CREATE | IN_MODIFY | IN_DELETE, 0, 0, 0);
    if (wd <= 0) sys_exit(9);

    long ff = sc6(257, -100, (long)(uintptr_t)"/tmp/in_test.txt", 0x242 /* O_RDWR|O_CREAT|O_TRUNC */, 0644, 0, 0);
    if (ff < 0) sys_exit(10);
    sc6(1, ff, (long)(uintptr_t)"ok", 2, 0, 0, 0);
    sc6(3, ff, 0, 0, 0, 0, 0);
    sc6(87, (long)(uintptr_t)"/tmp/in_test.txt", 0, 0, 0, 0, 0);

    ep = sc6(291, 0x80000, 0, 0, 0, 0, 0);
    ev.events = EPOLLIN;
    ev.data = 0x55667788ULL;
    if (sc6(233, ep, EPOLL_CTL_ADD, infd, (long)(uintptr_t)&ev, 0, 0) != 0) sys_exit(11);
    if (sc6(232, ep, (long)(uintptr_t)out, 2, 50, 0, 0) != 1 || out[0].data != 0x55667788ULL) sys_exit(12);

    uint8_t ibuf[256];
    int saw_create = 0, saw_delete = 0;
    for (int i = 0; i < 8; i++) {
        long rn = sc6(0, infd, (long)(uintptr_t)ibuf, sizeof(ibuf), 0, 0, 0);
        if (rn <= 0) break;
        struct inotify_event *ie = (struct inotify_event *)ibuf;
        if (ie->wd != wd) sys_exit(13);
        if (ie->mask & IN_CREATE) saw_create = 1;
        if (ie->mask & IN_DELETE) saw_delete = 1;
    }
    if (!saw_create || !saw_delete) sys_exit(14);
    if (sc6(255, infd, wd, 0, 0, 0, 0) != 0) sys_exit(15);
    sc6(3, ep, 0, 0, 0, 0, 0);
    sc6(3, infd, 0, 0, 0, 0, 0);

    /* 3. futex WAIT_BITSET (timeout -> -110), WAKE_BITSET, CMP_REQUEUE (mismatch -> -11, match -> 0) */
    uint32_t f1 = 7, f2 = 0;
    struct timespec short_ts = { 0, 15000000 };
    if (sc6(202, (long)(uintptr_t)&f1, FUTEX_WAIT_BITSET, 7, (long)(uintptr_t)&short_ts, 0, 0x01) != -110) {
        sys_exit(16);
    }
    if (sc6(202, (long)(uintptr_t)&f1, FUTEX_WAKE_BITSET, 1, 0, 0, 0x02) != 0) sys_exit(17);
    if (sc6(202, (long)(uintptr_t)&f1, FUTEX_CMP_REQUEUE, 1, 1, (long)(uintptr_t)&f2, 99) != -11) sys_exit(18);
    if (sc6(202, (long)(uintptr_t)&f1, FUTEX_CMP_REQUEUE, 1, 1, (long)(uintptr_t)&f2, 7) != 0) sys_exit(19);
    if (sc6(202, (long)(uintptr_t)&f1, FUTEX_REQUEUE, 1, 1, (long)(uintptr_t)&f2, 0) != 0) sys_exit(20);

    puts_raw("[TEST:linux-gui-ipc] PASS (timerfd+epoll+inotify+futex-bitset-requeue)\n");
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call gui_ipc_main\n"
);
