#include <stdint.h>
#include <stddef.h>

#define DRM_IOCTL_VERSION           0xc0406400UL
#define DRM_IOCTL_GET_CAP           0xc010640cUL
#define DRM_IOCTL_MODE_GETRESOURCES 0xc04064a0UL
#define DRM_IOCTL_MODE_SETCRTC      0xc06864a2UL
#define DRM_IOCTL_MODE_ADDFB        0xc01c64aeUL
#define DRM_IOCTL_MODE_PAGE_FLIP    0xc01864b0UL
#define DRM_IOCTL_MODE_CREATE_DUMB  0xc02064b2UL
#define DRM_IOCTL_MODE_MAP_DUMB     0xc01064b3UL
#define DRM_IOCTL_MODE_DESTROY_DUMB 0xc00464b4UL
#define EVIOCGVERSION               0x80044501UL
#define EVIOCGNAME_64               0x80404506UL
#define EVIOCGBIT_0_4               0x80044520UL

struct drm_version {
    int32_t major, minor, patch;
    uint32_t _pad;
    uint64_t name_len, name, date_len, date, desc_len, desc;
};

struct drm_get_cap {
    uint64_t capability, value;
};

struct drm_mode_card_res {
    uint64_t fb_id_ptr, crtc_id_ptr, connector_id_ptr, encoder_id_ptr;
    uint32_t count_fbs, count_crtcs, count_connectors, count_encoders;
    uint32_t min_width, max_width, min_height, max_height;
};

struct drm_mode_create_dumb {
    uint32_t height, width, bpp, flags, handle, pitch;
    uint64_t size;
};

struct drm_mode_map_dumb {
    uint32_t handle, pad;
    uint64_t offset;
};

struct drm_mode_fb_cmd {
    uint32_t fb_id, width, height, pitch, bpp, depth, handle;
};

struct drm_mode_crtc {
    uint64_t set_connectors_ptr;
    uint32_t count_connectors, crtc_id, fb_id, x, y, gamma_size, mode_valid;
    uint8_t  mode[68];
};

struct drm_mode_crtc_page_flip {
    uint32_t crtc_id, fb_id, flags, reserved;
    uint64_t user_data;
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

__attribute__((used)) static void drm_input_main(void) {
    /* 1. DRM/KMS /dev/dri/card0 */
    long fd = sc6(257, -100, (long)(uintptr_t)"/dev/dri/card0", 2 /* O_RDWR */, 0, 0, 0);
    if (fd < 0) sys_exit(1);

    char name[32] = {0};
    struct drm_version ver = {0};
    ver.name_len = sizeof(name);
    ver.name = (uint64_t)(uintptr_t)name;
    if (sc6(16, fd, (long)DRM_IOCTL_VERSION, (long)(uintptr_t)&ver, 0, 0, 0) != 0) sys_exit(2);
    if (name[0] != 'r') sys_exit(3);

    struct drm_get_cap cap = { 1 /* DRM_CAP_DUMB_BUFFER */, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_GET_CAP, (long)(uintptr_t)&cap, 0, 0, 0) != 0 || cap.value != 1) sys_exit(4);

    uint32_t crtc_id = 0, conn_id = 0, enc_id = 0;
    struct drm_mode_card_res res = {0};
    res.crtc_id_ptr = (uint64_t)(uintptr_t)&crtc_id;
    res.connector_id_ptr = (uint64_t)(uintptr_t)&conn_id;
    res.encoder_id_ptr = (uint64_t)(uintptr_t)&enc_id;
    res.count_crtcs = 1;
    res.count_connectors = 1;
    res.count_encoders = 1;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_GETRESOURCES, (long)(uintptr_t)&res, 0, 0, 0) != 0) sys_exit(5);
    if (crtc_id != 1 || conn_id != 3 || enc_id != 2) sys_exit(6);

    struct drm_mode_create_dumb cd = { 64, 64, 32, 0, 0, 0, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_CREATE_DUMB, (long)(uintptr_t)&cd, 0, 0, 0) != 0 || cd.handle == 0) sys_exit(7);

    struct drm_mode_map_dumb md = { cd.handle, 0, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_MAP_DUMB, (long)(uintptr_t)&md, 0, 0, 0) != 0 || md.offset == 0) sys_exit(8);

    long map = sc6(9, 0, (long)cd.size, 3 /* PROT_READ|PROT_WRITE */, 1 /* MAP_SHARED */, fd, (long)md.offset);
    if (map < 0 && map >= -4095) sys_exit(9);
    volatile uint32_t *px = (volatile uint32_t *)(uintptr_t)map;
    px[0] = 0x001E293B;
    px[1] = 0x0038BDF8;
    sc6(11, map, (long)cd.size, 0, 0, 0, 0);

    struct drm_mode_fb_cmd fb = { 0, 64, 64, cd.pitch, 32, 24, cd.handle };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_ADDFB, (long)(uintptr_t)&fb, 0, 0, 0) != 0 || fb.fb_id == 0) sys_exit(10);

    struct drm_mode_crtc crtc = {0};
    crtc.crtc_id = crtc_id;
    crtc.fb_id = fb.fb_id;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_SETCRTC, (long)(uintptr_t)&crtc, 0, 0, 0) != 0) sys_exit(11);

    struct drm_mode_crtc_page_flip pf = { crtc_id, fb.fb_id, 0, 0, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_PAGE_FLIP, (long)(uintptr_t)&pf, 0, 0, 0) != 0) sys_exit(12);

    uint32_t dhandle = cd.handle;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_DESTROY_DUMB, (long)(uintptr_t)&dhandle, 0, 0, 0) != 0) sys_exit(13);
    sc6(3, fd, 0, 0, 0, 0, 0);

    /* 2. evdev /dev/input/event0 (PS/2) and /dev/input/event1 (VirtIO-input) */
    long e0 = sc6(257, -100, (long)(uintptr_t)"/dev/input/event0", 0, 0, 0, 0);
    if (e0 < 0) sys_exit(14);
    uint32_t ev_ver = 0, ev_bits = 0;
    char ev_name[64] = {0};
    if (sc6(16, e0, (long)EVIOCGVERSION, (long)(uintptr_t)&ev_ver, 0, 0, 0) != 0 || ev_ver != 0x00010001) sys_exit(15);
    if (sc6(16, e0, (long)EVIOCGNAME_64, (long)(uintptr_t)ev_name, 0, 0, 0) <= 0) sys_exit(16);
    if (sc6(16, e0, (long)EVIOCGBIT_0_4, (long)(uintptr_t)&ev_bits, 0, 0, 0) != 4 || ev_bits == 0) sys_exit(17);
    sc6(3, e0, 0, 0, 0, 0, 0);

    long e1 = sc6(257, -100, (long)(uintptr_t)"/dev/input/event1", 0, 0, 0, 0);
    if (e1 >= 0) {
        ev_name[0] = 0;
        if (sc6(16, e1, (long)EVIOCGNAME_64, (long)(uintptr_t)ev_name, 0, 0, 0) <= 0) sys_exit(18);
        sc6(3, e1, 0, 0, 0, 0, 0);
    }

    puts_raw("[TEST:drm-input] PASS (drm-kms-dumb-pageflip+virtio-input-evdev)\n");
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call drm_input_main\n"
);
