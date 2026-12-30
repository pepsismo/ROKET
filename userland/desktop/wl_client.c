#include <stdint.h>
#include <stddef.h>

#define AF_UNIX     1
#define SOCK_STREAM 1
#define SOL_SOCKET  1
#define SCM_RIGHTS  1
#define PROT_READ   1
#define PROT_WRITE  2
#define MAP_SHARED  1

#define WL_DISPLAY_ID            1
#define WL_DISPLAY_SYNC          0
#define WL_DISPLAY_GET_REGISTRY  1
#define WL_CALLBACK_DONE         0
#define WL_REGISTRY_BIND         0
#define WL_COMPOSITOR_CREATE_SRF 0
#define WL_SHM_CREATE_POOL       0
#define WL_SHM_POOL_CREATE_BUF   0
#define WL_SURFACE_ATTACH        1
#define WL_SURFACE_COMMIT        6

#define BUF_W 180u
#define BUF_H 96u
#define BUF_STRIDE (BUF_W * 4u)
#define BUF_BYTES (BUF_STRIDE * BUF_H)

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

static size_t s_len(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static void write_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFF);
    p[1] = (uint8_t)((v >> 8) & 0xFF);
    p[2] = (uint8_t)((v >> 16) & 0xFF);
    p[3] = (uint8_t)((v >> 24) & 0xFF);
}

static uint32_t read_u32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static void fill_sockaddr_un(struct sockaddr_un *sa, const char *path) {
    uint8_t *p = (uint8_t *)sa;
    for (size_t i = 0; i < sizeof(*sa); i++) p[i] = 0;
    sa->sun_family = AF_UNIX;
    for (size_t i = 0; path[i] && i + 1 < sizeof(sa->sun_path); i++) {
        sa->sun_path[i] = path[i];
    }
}

static int send_bind(long fd, uint32_t reg_id, uint32_t name, const char *iface, uint32_t ver, uint32_t new_id) {
    uint8_t msg[64];
    uint32_t slen = (uint32_t)s_len(iface) + 1;
    uint32_t pad = (slen + 3u) & ~3u;
    uint32_t total = 8u + 4u + 4u + pad + 8u;
    for (uint32_t i = 0; i < total; i++) msg[i] = 0;
    write_u32(msg + 0, reg_id);
    write_u32(msg + 4, (total << 16) | WL_REGISTRY_BIND);
    write_u32(msg + 8, name);
    write_u32(msg + 12, slen);
    for (uint32_t i = 0; i < slen; i++) msg[16 + i] = (uint8_t)iface[i];
    write_u32(msg + 16 + pad, ver);
    write_u32(msg + 20 + pad, new_id);
    return sc3(1, fd, (long)(uintptr_t)msg, (long)total) == (long)total ? 0 : -1;
}

static int send_create_pool(long fd, uint32_t shm_id, uint32_t pool_id, int32_t shm_fd, int32_t size) {
    uint8_t msg[16];
    write_u32(msg + 0, shm_id);
    write_u32(msg + 4, (16u << 16) | WL_SHM_CREATE_POOL);
    write_u32(msg + 8, pool_id);
    write_u32(msg + 12, (uint32_t)size);

    struct iovec iov = { msg, sizeof(msg) };
    uint8_t cbuf[24];
    for (size_t i = 0; i < sizeof(cbuf); i++) cbuf[i] = 0;
    struct cmsghdr *ch = (struct cmsghdr *)cbuf;
    ch->cmsg_len = sizeof(struct cmsghdr) + 4;
    ch->cmsg_level = SOL_SOCKET;
    ch->cmsg_type = SCM_RIGHTS;
    *(int32_t *)(cbuf + sizeof(struct cmsghdr)) = shm_fd;

    struct msghdr mh = {0};
    mh.msg_iov = &iov;
    mh.msg_iovlen = 1;
    mh.msg_control = cbuf;
    mh.msg_controllen = sizeof(cbuf);
    return sc3(46, fd, (long)(uintptr_t)&mh, 0) == (long)sizeof(msg) ? 0 : -1;
}

__attribute__((used)) static void wl_client_main(void) {
    /* 1. Connect to /tmp/wayland-0 */
    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, "/tmp/wayland-0");
    long fd = -1;
    for (int i = 0; i < 20; i++) {
        fd = sc3(41, AF_UNIX, SOCK_STREAM, 0);
        if (fd < 0) sys_exit(1);
        if (sc3(42, fd, (long)(uintptr_t)&addr, sizeof(addr)) == 0) break;
        sc3(3, fd, 0, 0);
        fd = -1;
        struct timespec ts = { 0, 5000000 };
        sc3(35, (long)(uintptr_t)&ts, 0, 0);
    }
    if (fd < 0) sys_exit(2);

    /* 2. Allocate zero-copy wl_shm buffer via memfd_create */
    long mfd = sc3(319, (long)(uintptr_t)"wl_client_buf", 1 /* MFD_CLOEXEC */, 0);
    if (mfd < 0) sys_exit(3);
    if (sc3(77, mfd, (long)BUF_BYTES, 0) != 0) sys_exit(4);
    long map = sc6(9, 0, (long)BUF_BYTES, PROT_READ | PROT_WRITE, MAP_SHARED, mfd, 0);
    if (map < 0 && map >= -4095) sys_exit(5);
    uint32_t *px = (uint32_t *)(uintptr_t)map;
    for (uint32_t y = 0; y < BUF_H; y++) {
        for (uint32_t x = 0; x < BUF_W; x++) {
            uint32_t r = (x * 220u) / BUF_W;
            uint32_t g = 90u + (y * 140u) / BUF_H;
            uint32_t b = 220u - (x * 120u) / BUF_W;
            px[y * BUF_W + x] = (r << 16) | (g << 8) | b;
        }
    }

    /* 3. wl_display::get_registry(new_id=2) */
    uint8_t msg[32];
    write_u32(msg + 0, WL_DISPLAY_ID);
    write_u32(msg + 4, (12u << 16) | WL_DISPLAY_GET_REGISTRY);
    write_u32(msg + 8, 2);
    if (sc3(1, fd, (long)(uintptr_t)msg, 12) != 12) sys_exit(6);

    /* Read two wl_registry::global events */
    uint8_t rx[128];
    if (sc3(0, fd, (long)(uintptr_t)rx, sizeof(rx)) < 16) sys_exit(7);

    /* 4. Bind wl_compositor(id=3), wl_shm(id=4) */
    if (send_bind(fd, 2, 1, "wl_compositor", 4, 3) != 0) sys_exit(8);
    if (send_bind(fd, 2, 2, "wl_shm", 1, 4) != 0) sys_exit(9);

    /* 5. wl_compositor::create_surface(id=5) */
    write_u32(msg + 0, 3);
    write_u32(msg + 4, (12u << 16) | WL_COMPOSITOR_CREATE_SRF);
    write_u32(msg + 8, 5);
    if (sc3(1, fd, (long)(uintptr_t)msg, 12) != 12) sys_exit(10);

    /* 6. wl_shm::create_pool(id=6, fd=mfd via SCM_RIGHTS, size=BUF_BYTES) */
    if (send_create_pool(fd, 4, 6, (int32_t)mfd, (int32_t)BUF_BYTES) != 0) sys_exit(11);

    /* 7. wl_shm_pool::create_buffer(id=7, off=0, w, h, stride, XRGB8888=1) */
    write_u32(msg + 0, 6);
    write_u32(msg + 4, (32u << 16) | WL_SHM_POOL_CREATE_BUF);
    write_u32(msg + 8, 7);
    write_u32(msg + 12, 0);
    write_u32(msg + 16, BUF_W);
    write_u32(msg + 20, BUF_H);
    write_u32(msg + 24, BUF_STRIDE);
    write_u32(msg + 28, 1);
    if (sc3(1, fd, (long)(uintptr_t)msg, 32) != 32) sys_exit(12);

    /* 8. wl_surface::attach(buf=7, x=0, y=0) */
    write_u32(msg + 0, 5);
    write_u32(msg + 4, (20u << 16) | WL_SURFACE_ATTACH);
    write_u32(msg + 8, 7);
    write_u32(msg + 12, 0);
    write_u32(msg + 16, 0);
    if (sc3(1, fd, (long)(uintptr_t)msg, 20) != 20) sys_exit(13);

    /* 9. wl_surface::commit() */
    write_u32(msg + 0, 5);
    write_u32(msg + 4, (8u << 16) | WL_SURFACE_COMMIT);
    if (sc3(1, fd, (long)(uintptr_t)msg, 8) != 8) sys_exit(14);

    /* 10. wl_display::sync(cb=8) and wait for wl_callback::done */
    write_u32(msg + 0, WL_DISPLAY_ID);
    write_u32(msg + 4, (12u << 16) | WL_DISPLAY_SYNC);
    write_u32(msg + 8, 8);
    if (sc3(1, fd, (long)(uintptr_t)msg, 12) != 12) sys_exit(15);

    long rn = sc3(0, fd, (long)(uintptr_t)rx, sizeof(rx));
    if (rn < 12 || read_u32(rx) != 8 || (read_u32(rx + 4) & 0xFFFFu) != WL_CALLBACK_DONE) {
        sys_exit(16);
    }

    (void)sc3(11, map, (long)BUF_BYTES, 0);
    sc3(3, mfd, 0, 0);
    sc3(3, fd, 0, 0);
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call wl_client_main\n"
);
