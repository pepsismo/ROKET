#include <stdint.h>
#include <stddef.h>

#define DRM_IOCTL_VERSION                  0xc0406400UL
#define DRM_IOCTL_GEM_CLOSE                0x40086409UL
#define DRM_IOCTL_GET_CAP                  0xc010640cUL
#define DRM_IOCTL_SET_CLIENT_CAP           0x4010640dUL
#define DRM_IOCTL_SET_MASTER               0x0000641eUL
#define DRM_IOCTL_DROP_MASTER              0x0000641fUL
#define DRM_IOCTL_WAIT_VBLANK              0xc018643aUL
#define DRM_IOCTL_MODE_GETRESOURCES        0xc04064a0UL
#define DRM_IOCTL_MODE_SETCRTC             0xc06864a2UL
#define DRM_IOCTL_MODE_GETPROPERTY         0xc04064aaUL
#define DRM_IOCTL_MODE_GETPROPBLOB         0xc01064acUL
#define DRM_IOCTL_MODE_GETFB               0xc01c64adUL
#define DRM_IOCTL_MODE_ADDFB               0xc01c64aeUL
#define DRM_IOCTL_MODE_RMFB                0xc00464afUL
#define DRM_IOCTL_MODE_PAGE_FLIP           0xc01864b0UL
#define DRM_IOCTL_MODE_DIRTYFB             0xc01864b1UL
#define DRM_IOCTL_MODE_CREATE_DUMB         0xc02064b2UL
#define DRM_IOCTL_MODE_MAP_DUMB            0xc01064b3UL
#define DRM_IOCTL_MODE_DESTROY_DUMB        0xc00464b4UL
#define DRM_IOCTL_MODE_GETPLANERESOURCES   0xc01064b5UL
#define DRM_IOCTL_MODE_GETPLANE            0xc02064b6UL
#define DRM_IOCTL_MODE_ADDFB2              0xc06864b8UL
#define DRM_IOCTL_MODE_OBJ_GETPROPERTIES   0xc02064b9UL
#define DRM_IOCTL_MODE_ATOMIC              0xc03864bcUL
#define DRM_IOCTL_MODE_CREATEPROPBLOB      0xc01064bdUL
#define DRM_IOCTL_MODE_DESTROYPROPBLOB     0xc00464beUL

#define DRM_FORMAT_XRGB8888                0x34325258U
#define DRM_FORMAT_ARGB8888                0x34325241U
#define DRM_MODE_PAGE_FLIP_EVENT           0x00000001U
#define DRM_EVENT_FLIP_COMPLETE            0x00000002U
#define DRM_MODE_OBJECT_PLANE              0xeeeeeeeeU

#define EVIOCGVERSION                      0x80044501UL
#define EVIOCGNAME_64                      0x80404506UL
#define EVIOCGBIT_0_4                      0x80044520UL

struct drm_version {
    int32_t major, minor, patch;
    uint32_t _pad;
    uint64_t name_len, name, date_len, date, desc_len, desc;
};

struct drm_get_cap { uint64_t capability, value; };
struct drm_set_client_cap { uint64_t capability, value; };
struct drm_gem_close { uint32_t handle, pad; };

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

struct drm_mode_fb_cmd2 {
    uint32_t fb_id, width, height, pixel_format, flags;
    uint32_t handles[4], pitches[4], offsets[4];
    uint64_t modifier[4];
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

struct drm_event_vblank {
    uint32_t type, length;
    uint64_t user_data;
    uint32_t tv_sec, tv_usec, sequence, crtc_id;
};

struct drm_clip_rect { uint16_t x1, y1, x2, y2; };

struct drm_mode_fb_dirty_cmd {
    uint32_t fb_id, flags, color, num_clips;
    uint64_t clips_ptr;
};

struct drm_mode_get_plane_res {
    uint64_t plane_id_ptr;
    uint32_t count_planes, _pad;
};

struct drm_mode_get_plane {
    uint32_t plane_id, crtc_id, fb_id, possible_crtcs, gamma_size, count_format_types;
    uint64_t format_type_ptr;
};

struct drm_mode_obj_get_properties {
    uint64_t props_ptr, prop_values_ptr;
    uint32_t count_props, obj_id, obj_type, _pad;
};

struct drm_mode_get_property {
    uint64_t values_ptr, enum_blob_ptr;
    uint32_t prop_id, flags;
    char name[32];
    uint32_t count_values, count_enum_blobs;
};

struct drm_mode_create_blob {
    uint64_t data;
    uint32_t length, blob_id;
};

struct drm_mode_get_blob {
    uint32_t blob_id, length;
    uint64_t data;
};

struct drm_mode_atomic {
    uint32_t flags, count_objs;
    uint64_t objs_ptr, count_props_ptr, props_ptr, prop_values_ptr, reserved, user_data;
};

struct drm_wait_vblank_reply {
    uint32_t type, sequence;
    int64_t tval_sec, tval_usec;
};

struct roket_pollfd {
    int32_t fd;
    int16_t events;
    int16_t revents;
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

    if (sc6(16, fd, (long)DRM_IOCTL_SET_MASTER, 0, 0, 0, 0) != 0) sys_exit(2);

    char name[32] = {0};
    struct drm_version ver = {0};
    ver.name_len = sizeof(name);
    ver.name = (uint64_t)(uintptr_t)name;
    if (sc6(16, fd, (long)DRM_IOCTL_VERSION, (long)(uintptr_t)&ver, 0, 0, 0) != 0) sys_exit(3);
    if (name[0] != 'r') sys_exit(4);

    struct drm_get_cap cap = { 1 /* DRM_CAP_DUMB_BUFFER */, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_GET_CAP, (long)(uintptr_t)&cap, 0, 0, 0) != 0 || cap.value != 1) sys_exit(5);
    cap.capability = 6; /* DRM_CAP_TIMESTAMP_MONOTONIC */
    cap.value = 0;
    if (sc6(16, fd, (long)DRM_IOCTL_GET_CAP, (long)(uintptr_t)&cap, 0, 0, 0) != 0 || cap.value != 1) sys_exit(6);
    cap.capability = 8; /* DRM_CAP_CURSOR_WIDTH */
    cap.value = 0;
    if (sc6(16, fd, (long)DRM_IOCTL_GET_CAP, (long)(uintptr_t)&cap, 0, 0, 0) != 0 || cap.value != 64) sys_exit(7);

    struct drm_set_client_cap ccap = { 2 /* UNIVERSAL_PLANES */, 1 };
    if (sc6(16, fd, (long)DRM_IOCTL_SET_CLIENT_CAP, (long)(uintptr_t)&ccap, 0, 0, 0) != 0) sys_exit(8);
    ccap.capability = 3; /* ATOMIC */
    if (sc6(16, fd, (long)DRM_IOCTL_SET_CLIENT_CAP, (long)(uintptr_t)&ccap, 0, 0, 0) != 0) sys_exit(9);

    uint32_t crtc_id = 0, conn_id = 0, enc_id = 0;
    struct drm_mode_card_res res = {0};
    res.crtc_id_ptr = (uint64_t)(uintptr_t)&crtc_id;
    res.connector_id_ptr = (uint64_t)(uintptr_t)&conn_id;
    res.encoder_id_ptr = (uint64_t)(uintptr_t)&enc_id;
    res.count_crtcs = 1;
    res.count_connectors = 1;
    res.count_encoders = 1;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_GETRESOURCES, (long)(uintptr_t)&res, 0, 0, 0) != 0) sys_exit(10);
    if (crtc_id != 1 || conn_id != 3 || enc_id != 2) sys_exit(11);

    /* Planes + Properties */
    uint32_t plane_id = 0;
    struct drm_mode_get_plane_res pres = { (uint64_t)(uintptr_t)&plane_id, 1, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_GETPLANERESOURCES, (long)(uintptr_t)&pres, 0, 0, 0) != 0 || plane_id != 4) sys_exit(12);

    uint32_t fmts[4] = {0};
    struct drm_mode_get_plane gp = {0};
    gp.plane_id = plane_id;
    gp.count_format_types = 4;
    gp.format_type_ptr = (uint64_t)(uintptr_t)fmts;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_GETPLANE, (long)(uintptr_t)&gp, 0, 0, 0) != 0) sys_exit(13);
    if (gp.count_format_types < 2 || fmts[0] != DRM_FORMAT_XRGB8888 || fmts[1] != DRM_FORMAT_ARGB8888) sys_exit(14);

    uint32_t prop_ids[10] = {0};
    uint64_t prop_vals[10] = {0};
    struct drm_mode_obj_get_properties oprops = {
        (uint64_t)(uintptr_t)prop_ids,
        (uint64_t)(uintptr_t)prop_vals,
        10, plane_id, DRM_MODE_OBJECT_PLANE, 0
    };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_OBJ_GETPROPERTIES, (long)(uintptr_t)&oprops, 0, 0, 0) != 0 || oprops.count_props < 2) sys_exit(15);

    struct drm_mode_get_property prop = {0};
    prop.prop_id = prop_ids[0];
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_GETPROPERTY, (long)(uintptr_t)&prop, 0, 0, 0) != 0) sys_exit(16);
    if (prop.name[0] != 't' || prop_vals[0] != 1 /* Primary */) sys_exit(17);

    /* Property blobs */
    uint8_t blob_in[8] = { 1, 2, 3, 4, 5, 6, 7, 8 };
    uint8_t blob_out[8] = {0};
    struct drm_mode_create_blob cb = { (uint64_t)(uintptr_t)blob_in, 8, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_CREATEPROPBLOB, (long)(uintptr_t)&cb, 0, 0, 0) != 0 || cb.blob_id == 0) sys_exit(18);
    struct drm_mode_get_blob gb = { cb.blob_id, 8, (uint64_t)(uintptr_t)blob_out };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_GETPROPBLOB, (long)(uintptr_t)&gb, 0, 0, 0) != 0 || gb.length != 8 || blob_out[7] != 8) sys_exit(19);
    uint32_t del_blob = cb.blob_id;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_DESTROYPROPBLOB, (long)(uintptr_t)&del_blob, 0, 0, 0) != 0) sys_exit(20);

    /* WAIT_VBLANK */
    struct drm_wait_vblank_reply vb = {0};
    if (sc6(16, fd, (long)DRM_IOCTL_WAIT_VBLANK, (long)(uintptr_t)&vb, 0, 0, 0) != 0 || vb.sequence == 0) sys_exit(21);

    /* Dumb buffer + ADDFB2 + GETFB + DIRTYFB */
    struct drm_mode_create_dumb cd = { 64, 64, 32, 0, 0, 0, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_CREATE_DUMB, (long)(uintptr_t)&cd, 0, 0, 0) != 0 || cd.handle == 0) sys_exit(22);

    struct drm_mode_map_dumb md = { cd.handle, 0, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_MAP_DUMB, (long)(uintptr_t)&md, 0, 0, 0) != 0 || md.offset == 0) sys_exit(23);

    long map = sc6(9, 0, (long)cd.size, 3 /* PROT_READ|PROT_WRITE */, 1 /* MAP_SHARED */, fd, (long)md.offset);
    if (map < 0 && map >= -4095) sys_exit(24);
    volatile uint32_t *px = (volatile uint32_t *)(uintptr_t)map;
    px[0] = 0x001E293B;
    px[1] = 0x0038BDF8;
    sc6(11, map, (long)cd.size, 0, 0, 0, 0);

    struct drm_mode_fb_cmd2 fb2 = {0};
    fb2.width = 64;
    fb2.height = 64;
    fb2.pixel_format = DRM_FORMAT_XRGB8888;
    fb2.handles[0] = cd.handle;
    fb2.pitches[0] = cd.pitch;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_ADDFB2, (long)(uintptr_t)&fb2, 0, 0, 0) != 0 || fb2.fb_id == 0) sys_exit(25);

    struct drm_mode_fb_cmd gfb = { fb2.fb_id, 0, 0, 0, 0, 0, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_GETFB, (long)(uintptr_t)&gfb, 0, 0, 0) != 0 || gfb.width != 64 || gfb.handle != cd.handle) sys_exit(26);

    struct drm_clip_rect clip = { 0, 0, 32, 32 };
    struct drm_mode_fb_dirty_cmd dirty = { fb2.fb_id, 0, 0, 1, (uint64_t)(uintptr_t)&clip };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_DIRTYFB, (long)(uintptr_t)&dirty, 0, 0, 0) != 0) sys_exit(27);

    struct drm_mode_crtc crtc = {0};
    crtc.crtc_id = crtc_id;
    crtc.fb_id = fb2.fb_id;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_SETCRTC, (long)(uintptr_t)&crtc, 0, 0, 0) != 0) sys_exit(28);

    /* PAGE_FLIP with DRM_MODE_PAGE_FLIP_EVENT + poll + read */
    struct drm_mode_crtc_page_flip pf = { crtc_id, fb2.fb_id, DRM_MODE_PAGE_FLIP_EVENT, 0, 0xCAFEBABE12345678ULL };
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_PAGE_FLIP, (long)(uintptr_t)&pf, 0, 0, 0) != 0) sys_exit(29);

    struct roket_pollfd pfd = { (int32_t)fd, 1 /* POLLIN */, 0 };
    if (sc6(7, (long)(uintptr_t)&pfd, 1, 100, 0, 0, 0) != 1 || (pfd.revents & 1) == 0) sys_exit(30);

    struct drm_event_vblank ev = {0};
    if (sc6(0, fd, (long)(uintptr_t)&ev, (long)sizeof(ev), 0, 0, 0) != (long)sizeof(ev)) sys_exit(31);
    if (ev.type != DRM_EVENT_FLIP_COMPLETE || ev.length != 32 || ev.user_data != 0xCAFEBABE12345678ULL || ev.crtc_id != 1) sys_exit(32);

    /* MODE_ATOMIC commit setting FB_ID (14) on plane 4 with flip event */
    uint32_t a_objs[1] = { plane_id };
    uint32_t a_cnts[1] = { 1 };
    uint32_t a_props[1] = { 14 /* FB_ID */ };
    uint64_t a_vals[1] = { fb2.fb_id };
    struct drm_mode_atomic atom = {0};
    atom.flags = DRM_MODE_PAGE_FLIP_EVENT;
    atom.count_objs = 1;
    atom.objs_ptr = (uint64_t)(uintptr_t)a_objs;
    atom.count_props_ptr = (uint64_t)(uintptr_t)a_cnts;
    atom.props_ptr = (uint64_t)(uintptr_t)a_props;
    atom.prop_values_ptr = (uint64_t)(uintptr_t)a_vals;
    atom.user_data = 0xDEADBEEF00000042ULL;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_ATOMIC, (long)(uintptr_t)&atom, 0, 0, 0) != 0) sys_exit(33);
    if (sc6(0, fd, (long)(uintptr_t)&ev, (long)sizeof(ev), 0, 0, 0) != (long)sizeof(ev)) sys_exit(34);
    if (ev.user_data != 0xDEADBEEF00000042ULL) sys_exit(35);

    /* RMFB + DROP_MASTER + GEM_CLOSE */
    uint32_t rm_id = fb2.fb_id;
    if (sc6(16, fd, (long)DRM_IOCTL_MODE_RMFB, (long)(uintptr_t)&rm_id, 0, 0, 0) != 0) sys_exit(36);
    if (sc6(16, fd, (long)DRM_IOCTL_DROP_MASTER, 0, 0, 0, 0) != 0) sys_exit(37);
    struct drm_gem_close gc = { cd.handle, 0 };
    if (sc6(16, fd, (long)DRM_IOCTL_GEM_CLOSE, (long)(uintptr_t)&gc, 0, 0, 0) != 0) sys_exit(38);
    sc6(3, fd, 0, 0, 0, 0, 0);

    /* 2. evdev /dev/input/event0 (PS/2) and /dev/input/event1 (VirtIO-input/xHCI) */
    long e0 = sc6(257, -100, (long)(uintptr_t)"/dev/input/event0", 0, 0, 0, 0);
    if (e0 < 0) sys_exit(39);
    uint32_t ev_ver = 0, ev_bits = 0;
    char ev_name[64] = {0};
    if (sc6(16, e0, (long)EVIOCGVERSION, (long)(uintptr_t)&ev_ver, 0, 0, 0) != 0 || ev_ver != 0x00010001) sys_exit(40);
    if (sc6(16, e0, (long)EVIOCGNAME_64, (long)(uintptr_t)ev_name, 0, 0, 0) <= 0) sys_exit(41);
    if (sc6(16, e0, (long)EVIOCGBIT_0_4, (long)(uintptr_t)&ev_bits, 0, 0, 0) != 4 || ev_bits == 0) sys_exit(42);
    sc6(3, e0, 0, 0, 0, 0, 0);

    long e1 = sc6(257, -100, (long)(uintptr_t)"/dev/input/event1", 0, 0, 0, 0);
    if (e1 >= 0) {
        ev_name[0] = 0;
        if (sc6(16, e1, (long)EVIOCGNAME_64, (long)(uintptr_t)ev_name, 0, 0, 0) <= 0) sys_exit(43);
        sc6(3, e1, 0, 0, 0, 0, 0);
    }

    puts_raw("[TEST:drm-input] PASS (drm-kms-full+planes+props+blobs+vblank+flip-event+atomic+evdev)\n");
    sys_exit(0);
}

__asm__(
    ".global _start\n"
    "_start:\n"
    "    xor %rbp, %rbp\n"
    "    and $-16, %rsp\n"
    "    call drm_input_main\n"
);
