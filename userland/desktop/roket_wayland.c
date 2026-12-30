#include <stdint.h>
#include <stddef.h>

#define AF_UNIX     1
#define SOCK_STREAM 1
#define SOL_SOCKET  1
#define SCM_RIGHTS  1
#define PROT_READ   1
#define PROT_WRITE  2
#define MAP_SHARED  1
#define MS_SYNC     4

#define WL_DISPLAY_ID            1
#define WL_DISPLAY_SYNC          0
#define WL_DISPLAY_GET_REGISTRY  1
#define WL_CALLBACK_DONE         0
#define WL_REGISTRY_BIND         0
#define WL_REGISTRY_GLOBAL       0
#define WL_COMPOSITOR_CREATE_SRF 0
#define WL_SHM_CREATE_POOL       0
#define WL_SHM_POOL_CREATE_BUF   0
#define WL_SURFACE_ATTACH        1
#define WL_SURFACE_COMMIT        6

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

struct roket_fb_fix_screeninfo {
    char id[16];
    uint64_t smem_start;
    uint32_t smem_len;
    uint32_t type;
    uint32_t type_aux;
    uint32_t visual;
    uint16_t xpanstep;
    uint16_t ypanstep;
    uint16_t ywrapstep;
    uint16_t _pad0;
    uint32_t line_length;
    uint32_t _pad1;
    uint64_t mmio_start;
    uint32_t mmio_len;
    uint32_t accel;
    uint16_t capabilities;
    uint16_t reserved[2];
    uint16_t _pad2;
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

static int s_eq(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && b[i]) {
        if (a[i] != b[i]) return 0;
        i++;
    }
    return a[i] == b[i];
}

static void puts_raw(const char *s) {
    sc3(1, 1, (long)(uintptr_t)s, (long)s_len(s));
}

static void fill_sockaddr_un(struct sockaddr_un *sa, const char *path) {
    uint8_t *p = (uint8_t *)sa;
    for (size_t i = 0; i < sizeof(*sa); i++) p[i] = 0;
    sa->sun_family = AF_UNIX;
    for (size_t i = 0; path[i] && i + 1 < sizeof(sa->sun_path); i++) {
        sa->sun_path[i] = path[i];
    }
}

static uint32_t read_u32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static void write_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFF);
    p[1] = (uint8_t)((v >> 8) & 0xFF);
    p[2] = (uint8_t)((v >> 16) & 0xFF);
    p[3] = (uint8_t)((v >> 24) & 0xFF);
}

static int wl_send_global(long fd, uint32_t reg_id, uint32_t name, const char *iface, uint32_t ver) {
    uint8_t msg[64];
    uint32_t slen = (uint32_t)s_len(iface) + 1;
    uint32_t pad = (slen + 3u) & ~3u;
    uint32_t total = 8u + 4u + 4u + pad + 4u;
    if (total > sizeof(msg)) return -1;
    for (uint32_t i = 0; i < total; i++) msg[i] = 0;
    write_u32(msg + 0, reg_id);
    write_u32(msg + 4, (total << 16) | WL_REGISTRY_GLOBAL);
    write_u32(msg + 8, name);
    write_u32(msg + 12, slen);
    for (uint32_t i = 0; i < slen; i++) msg[16 + i] = (uint8_t)iface[i];
    write_u32(msg + 16 + pad, ver);
    return sc3(1, fd, (long)(uintptr_t)msg, (long)total) == (long)total ? 0 : -1;
}

static int wl_send_callback_done(long fd, uint32_t cb_id, uint32_t serial) {
    uint8_t msg[12];
    write_u32(msg + 0, cb_id);
    write_u32(msg + 4, (12u << 16) | WL_CALLBACK_DONE);
    write_u32(msg + 8, serial);
    return sc3(1, fd, (long)(uintptr_t)msg, 12) == 12 ? 0 : -1;
}

static long recv_wl_msg(long fd, uint8_t *buf, size_t cap, int32_t *out_fd) {
    *out_fd = -1;
    struct iovec iov = { buf, cap };
    uint8_t cbuf[32];
    for (size_t i = 0; i < sizeof(cbuf); i++) cbuf[i] = 0;
    struct msghdr mh = {0};
    mh.msg_iov = &iov;
    mh.msg_iovlen = 1;
    mh.msg_control = cbuf;
    mh.msg_controllen = sizeof(cbuf);
    long n = sc3(47, fd, (long)(uintptr_t)&mh, 0);
    if (n > 0 && mh.msg_controllen >= sizeof(struct cmsghdr) + 4) {
        struct cmsghdr *ch = (struct cmsghdr *)cbuf;
        if (ch->cmsg_level == SOL_SOCKET && ch->cmsg_type == SCM_RIGHTS) {
            *out_fd = *(int32_t *)(cbuf + sizeof(struct cmsghdr));
        }
    }
    return n;
}

static void draw_rect(volatile uint32_t *fb, uint32_t xres, uint32_t yres,
                      uint32_t x, uint32_t y, uint32_t w, uint32_t h, uint32_t color) {
    for (uint32_t dy = 0; dy < h && y + dy < yres; dy++) {
        for (uint32_t dx = 0; dx < w && x + dx < xres; dx++) {
            fb[(y + dy) * xres + (x + dx)] = color;
        }
    }
}

static void present_xfce_desktop(const uint32_t *shm, uint32_t bw, uint32_t bh, uint32_t stride) {
    long fbfd = sc6(257, -100, (long)(uintptr_t)"/dev/fb0", 2 /* O_RDWR */, 0, 0, 0);
    if (fbfd < 0) return;

    uint32_t vinfo[40];
    struct roket_fb_fix_screeninfo finfo;
    if (sc3(16, fbfd, 0x4600, (long)(uintptr_t)vinfo) != 0 ||
        sc3(16, fbfd, 0x4602, (long)(uintptr_t)&finfo) != 0) {
        sc3(3, fbfd, 0, 0);
        return;
    }
    uint32_t xres = vinfo[0];
    uint32_t yres = vinfo[1];
    uint32_t bpp  = vinfo[6];
    if (xres < 320 || yres < 200 || bpp != 32) {
        sc3(3, fbfd, 0, 0);
        return;
    }

    size_t map_len = (size_t)finfo.smem_len;
    long raw = sc6(9, 0, (long)map_len, PROT_READ | PROT_WRITE, MAP_SHARED, fbfd, 0);
    if (raw < 0 && raw >= -4095) {
        sc3(3, fbfd, 0, 0);
        return;
    }
    volatile uint32_t *fb = (volatile uint32_t *)(uintptr_t)raw;

    /* XFCE-style 24px top panel */
    draw_rect(fb, xres, yres, 0, 0, xres, 24, 0x00232A34);
    draw_rect(fb, xres, yres, 0, 23, xres, 1, 0x0038BDF8);
    draw_rect(fb, xres, yres, 6, 4, 72, 16, 0x00334155);   /* Applications badge */
    draw_rect(fb, xres, yres, 10, 8, 8, 8, 0x0038BDF8);    /* XFCE-blue accent icon */
    draw_rect(fb, xres, yres, xres - 64, 4, 58, 16, 0x00334155); /* clock/status pill */

    /* Framed wl_shm window */
    uint32_t wx = (xres > bw + 40) ? (xres - bw - 28) : 16;
    uint32_t wy = 132;
    if (wy + bh + 22 > yres) wy = 36;
    draw_rect(fb, xres, yres, wx - 2, wy - 20, bw + 4, bh + 22, 0x001E293B);
    draw_rect(fb, xres, yres, wx, wy - 18, bw, 16, 0x002E3A4A);
    draw_rect(fb, xres, yres, wx + bw - 14, wy - 15, 10, 10, 0x00EF4444); /* close button */

    uint32_t stride_px = stride / 4u;
    for (uint32_t y = 0; y < bh && wy + y < yres; y++) {
        for (uint32_t x = 0; x < bw && wx + x < xres; x++) {
            fb[(wy + y) * xres + (wx + x)] = shm[y * stride_px + x] & 0x00FFFFFFu;
        }
    }

    (void)sc3(26, raw, (long)map_len, MS_SYNC); /* msync */
    (void)sc3(11, raw, (long)map_len, 0);       /* munmap */
    sc3(3, fbfd, 0, 0);
}

__attribute__((used)) static void wayland_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    const char **argv = (const char **)(sp + 1);
    int demo_mode = (argc >= 2 && s_eq(argv[1], "--demo"));

    const char sock_path[] = "/tmp/wayland-0";
    sc3(87, (long)(uintptr_t)sock_path, 0, 0);

    struct sockaddr_un addr;
    fill_sockaddr_un(&addr, sock_path);

    long sfd = sc3(41, AF_UNIX, SOCK_STREAM, 0);
    if (sfd < 0) sys_exit(1);
    if (sc3(49, sfd, (long)(uintptr_t)&addr, sizeof(addr)) != 0) sys_exit(2);
    if (sc3(50, sfd, 4, 0) != 0) sys_exit(3);

    long child_pid = -1;
    if (demo_mode) {
        child_pid = sc3(57, 0, 0, 0);
        if (child_pid < 0) sys_exit(4);
        if (child_pid == 0) {
            sc3(3, sfd, 0, 0);
            char *cargv[2] = { "/bin/wl_client.elf", NULL };
            char *cenvp[2] = { "WAYLAND_DISPLAY=/tmp/wayland-0", NULL };
            sc3(59, (long)(uintptr_t)"/bin/wl_client.elf", (long)(uintptr_t)cargv, (long)(uintptr_t)cenvp);
            sys_exit(127);
        }
    }

    long cfd = sc6(288, sfd, 0, 0, 0, 0, 0);
    if (cfd < 0) sys_exit(5);

    uint32_t reg_id = 0, comp_id = 0, shm_id = 0, pool_id = 0, buf_id = 0, surf_id = 0;
    uint32_t buf_w = 0, buf_h = 0, buf_stride = 0, buf_off = 0;
    int32_t pool_fd = -1;
    long pool_size = 0;
    int attached = 0, committed = 0, got_sync = 0;

    uint8_t rx[256];
    while (!(committed && got_sync)) {
        int32_t rfd = -1;
        long n = recv_wl_msg(cfd, rx, sizeof(rx), &rfd);
        if (n < 8) break;

        long off = 0;
        while (off + 8 <= n) {
            uint32_t obj = read_u32(rx + off);
            uint32_t word = read_u32(rx + off + 4);
            uint32_t sz = word >> 16;
            uint32_t op = word & 0xFFFFu;
            if (sz < 8 || off + sz > n) break;
            const uint8_t *args = rx + off + 8;

            if (obj == WL_DISPLAY_ID && op == WL_DISPLAY_GET_REGISTRY && sz >= 12) {
                reg_id = read_u32(args);
                wl_send_global(cfd, reg_id, 1, "wl_compositor", 4);
                wl_send_global(cfd, reg_id, 2, "wl_shm", 1);
            } else if (obj == WL_DISPLAY_ID && op == WL_DISPLAY_SYNC && sz >= 12) {
                uint32_t cb_id = read_u32(args);
                wl_send_callback_done(cfd, cb_id, 1);
                got_sync = 1;
            } else if (reg_id && obj == reg_id && op == WL_REGISTRY_BIND && sz >= 20) {
                uint32_t name = read_u32(args);
                uint32_t slen = read_u32(args + 4);
                uint32_t pad = (slen + 3u) & ~3u;
                if (8u + 4u + 4u + pad + 8u <= sz) {
                    uint32_t new_id = read_u32(args + 8 + pad + 4);
                    if (name == 1) comp_id = new_id;
                    else if (name == 2) shm_id = new_id;
                }
            } else if (comp_id && obj == comp_id && op == WL_COMPOSITOR_CREATE_SRF && sz >= 12) {
                surf_id = read_u32(args);
            } else if (shm_id && obj == shm_id && op == WL_SHM_CREATE_POOL && sz >= 16) {
                pool_id = read_u32(args);
                pool_size = (long)(int32_t)read_u32(args + 4);
                if (rfd >= 0) {
                    pool_fd = rfd;
                    rfd = -1;
                }
            } else if (pool_id && obj == pool_id && op == WL_SHM_POOL_CREATE_BUF && sz >= 32) {
                buf_id = read_u32(args + 0);
                buf_off = read_u32(args + 4);
                buf_w = read_u32(args + 8);
                buf_h = read_u32(args + 12);
                buf_stride = read_u32(args + 16);
            } else if (surf_id && obj == surf_id && op == WL_SURFACE_ATTACH && sz >= 20) {
                if (read_u32(args) == buf_id) attached = 1;
            } else if (surf_id && obj == surf_id && op == WL_SURFACE_COMMIT) {
                if (attached && pool_fd >= 0 && pool_size > 0 && buf_w > 0 && buf_h > 0 &&
                    (long)(buf_off + buf_h * buf_stride) <= pool_size) {
                    long map = sc6(9, 0, pool_size, PROT_READ, MAP_SHARED, pool_fd, 0);
                    if (!(map < 0 && map >= -4095)) {
                        const uint32_t *pixels = (const uint32_t *)(uintptr_t)(map + buf_off);
                        present_xfce_desktop(pixels, buf_w, buf_h, buf_stride);
                        (void)sc3(11, map, pool_size, 0);
                        committed = 1;
                    }
                }
            }
            off += sz;
        }
        if (rfd >= 0) sc3(3, rfd, 0, 0);
    }

    if (pool_fd >= 0) sc3(3, pool_fd, 0, 0);
    sc3(3, cfd, 0, 0);
    sc3(3, sfd, 0, 0);
    sc3(87, (long)(uintptr_t)sock_path, 0, 0);

    if (demo_mode) {
        int32_t wstatus = -1;
        if (sc6(61, child_pid, (long)(uintptr_t)&wstatus, 0, 0, 0, 0) != child_pid) sys_exit(6);
        if (!committed || !got_sync || ((wstatus >> 8) & 0xFF) != 0) sys_exit(7);
        puts_raw("[TEST:wayland-shm] PASS (wl_display+wl_registry+wl_shm+scm_rights+wl_surface-commit+xfce-panel)\n");
    }
    sys_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call wayland_main\n\t"
        "ud2\n\t"
    );
}
