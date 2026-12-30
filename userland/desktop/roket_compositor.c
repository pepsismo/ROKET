#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include <wayland-server.h>
#include <xkbcommon/xkbcommon.h>
#include "xdg-shell-server-protocol.h"
#include "wlr-layer-shell-unstable-v1-server-protocol.h"

#define MAX_INPUT_FDS 4
#define MAX_SURFACES  64
#define MAX_CLIENTS   32

/* Minimal self-contained Linux DRM/KMS ABI for double-buffered /dev/dri/card0 */
#define RK_DRM_IOCTL_GET_CAP           0xc010640cUL
#define RK_DRM_IOCTL_SET_MASTER        0x0000641eUL
#define RK_DRM_IOCTL_DROP_MASTER       0x0000641fUL
#define RK_DRM_IOCTL_MODE_GETRESOURCES 0xc04064a0UL
#define RK_DRM_IOCTL_MODE_SETCRTC      0xc06864a2UL
#define RK_DRM_IOCTL_MODE_GETCONNECTOR 0xc05064a7UL
#define RK_DRM_IOCTL_MODE_RMFB         0xc00464afUL
#define RK_DRM_IOCTL_MODE_PAGE_FLIP    0xc01864b0UL
#define RK_DRM_IOCTL_MODE_CREATE_DUMB  0xc02064b2UL
#define RK_DRM_IOCTL_MODE_MAP_DUMB     0xc01064b3UL
#define RK_DRM_IOCTL_MODE_DESTROY_DUMB 0xc00464b4UL
#define RK_DRM_IOCTL_MODE_ADDFB2       0xc06864b8UL
#define RK_DRM_CAP_DUMB_BUFFER         1ULL
#define RK_DRM_FORMAT_XRGB8888         0x34325258U
#define RK_DRM_MODE_PAGE_FLIP_EVENT    1U

struct rk_drm_get_cap { uint64_t capability, value; };
struct rk_drm_card_res {
    uint64_t fb_id_ptr, crtc_id_ptr, connector_id_ptr, encoder_id_ptr;
    uint32_t count_fbs, count_crtcs, count_connectors, count_encoders;
    uint32_t min_width, max_width, min_height, max_height;
};
struct rk_drm_get_connector {
    uint64_t encoders_ptr, modes_ptr, props_ptr, prop_values_ptr;
    uint32_t count_modes, count_props, count_encoders, encoder_id;
    uint32_t connector_id, connector_type, connector_type_id, connection;
    uint32_t mm_width, mm_height, subpixel, pad;
};
struct rk_drm_mode_modeinfo {
    uint32_t clock;
    uint16_t hdisplay, hsync_start, hsync_end, htotal, hskew;
    uint16_t vdisplay, vsync_start, vsync_end, vtotal, vscan;
    uint32_t vrefresh, flags, type;
    char name[32];
};
struct rk_drm_create_dumb {
    uint32_t height, width, bpp, flags, handle, pitch;
    uint64_t size;
};
struct rk_drm_map_dumb { uint32_t handle, pad; uint64_t offset; };
struct rk_drm_fb_cmd2 {
    uint32_t fb_id, width, height, pixel_format, flags;
    uint32_t handles[4], pitches[4], offsets[4];
    uint64_t modifier[4];
};
struct rk_drm_crtc {
    uint64_t set_connectors_ptr;
    uint32_t count_connectors, crtc_id, fb_id, x, y, gamma_size, mode_valid;
    struct rk_drm_mode_modeinfo mode;
};
struct rk_drm_page_flip {
    uint32_t crtc_id, fb_id, flags, reserved;
    uint64_t user_data;
};
struct rk_drm_event_vblank {
    uint32_t type, length;
    uint64_t user_data;
    uint32_t tv_sec, tv_usec, sequence, crtc_id;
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

enum surface_role {
    ROLE_NONE = 0,
    ROLE_TOPLEVEL = 1,
    ROLE_LAYER = 2,
};

struct compositor_surface {
    struct wl_client *client;
    struct wl_resource *surface_res;
    struct wl_resource *xdg_surface_res;
    struct wl_resource *xdg_toplevel_res;
    struct wl_resource *xdg_popup_res;
    struct wl_resource *layer_surface_res;
    struct wl_resource *pending_buffer;
    struct wl_resource *pending_frame_cb;
    enum surface_role role;
    int configured;

    uint32_t *pixels;
    int w;
    int h;
    int stride;
    uint32_t fmt;
    int x;
    int y;
    int pos_init;
    int maximized;
    int saved_x;
    int saved_y;

    /* zwlr_layer_surface_v1 state */
    uint32_t layer;
    uint32_t anchor;
    uint32_t req_w;
    uint32_t req_h;
    int32_t exclusive_zone;
    int32_t m_top;
    int32_t m_right;
    int32_t m_bottom;
    int32_t m_left;
};

struct compositor_state {
    struct wl_display *display;
    struct wl_event_loop *loop;

    int fb_fd;
    volatile uint32_t *fb_ptr;
    size_t fb_len;
    uint32_t fb_w;
    uint32_t fb_h;
    uint32_t fb_stride_px;

    int drm_fd;
    int use_kms;
    uint32_t kms_crtc_id;
    uint32_t kms_conn_id;
    uint32_t kms_handles[2];
    uint32_t kms_fbs[2];
    volatile uint32_t *kms_ptrs[2];
    size_t kms_size;
    int kms_back;
    int kms_flip_pending;
    struct wl_event_source *drm_ev_src;

    int ksurf_fd;
    uint8_t *ksurf_buf;
    size_t ksurf_cap;
    uint32_t ksurf_buttons;

    int input_fds[MAX_INPUT_FDS];
    struct wl_event_source *input_srcs[MAX_INPUT_FDS];
    int input_count;

    struct wl_resource *pointer_res[MAX_CLIENTS];
    struct wl_resource *keyboard_res[MAX_CLIENTS];

    struct compositor_surface *surfaces[MAX_SURFACES];
    int surface_count;
    int toplevel_spawned;

    struct compositor_surface *pointer_focus_surf;
    struct compositor_surface *kb_focus_surf;
    struct compositor_surface *drag_surf;
    int pointer_x;
    int pointer_y;
    int drag_off_x;
    int drag_off_y;
    uint32_t mods_depressed;

    int test_mode;
    int demo_mode;
    int layer_committed;
    int layer_w;
    int layer_h;
    int toplevel_frames;
    int toplevel_w;
    int toplevel_h;
    size_t toplevel_nonzero_px;
    int input_sent;
    uint32_t input_sent_ms;
    int done;
    uint32_t serial;
};

static struct compositor_state g_state;
static volatile sig_atomic_t g_sigterm = 0;

static void handle_sig(int sig) {
    (void)sig;
    g_sigterm = 1;
}

static uint32_t next_serial(void) {
    return ++g_state.serial;
}

static uint32_t now_ms(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) return 0;
    return (uint32_t)((uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u);
}

static struct wl_resource *find_pointer_for_client(struct wl_client *c) {
    if (!c) return NULL;
    for (int i = 0; i < MAX_CLIENTS; i++) {
        if (g_state.pointer_res[i] && wl_resource_get_client(g_state.pointer_res[i]) == c) {
            return g_state.pointer_res[i];
        }
    }
    return NULL;
}

static struct wl_resource *find_keyboard_for_client(struct wl_client *c) {
    if (!c) return NULL;
    for (int i = 0; i < MAX_CLIENTS; i++) {
        if (g_state.keyboard_res[i] && wl_resource_get_client(g_state.keyboard_res[i]) == c) {
            return g_state.keyboard_res[i];
        }
    }
    return NULL;
}

static void add_surface(struct compositor_surface *s) {
    if (g_state.surface_count < MAX_SURFACES) {
        g_state.surfaces[g_state.surface_count++] = s;
    }
}

static void remove_surface(struct compositor_surface *s) {
    for (int i = 0; i < g_state.surface_count; i++) {
        if (g_state.surfaces[i] == s) {
            for (int j = i; j + 1 < g_state.surface_count; j++) {
                g_state.surfaces[j] = g_state.surfaces[j + 1];
            }
            g_state.surfaces[--g_state.surface_count] = NULL;
            break;
        }
    }
}

static void raise_surface(struct compositor_surface *s) {
    if (!s || s->role != ROLE_TOPLEVEL) return;
    int idx = -1;
    for (int i = 0; i < g_state.surface_count; i++) {
        if (g_state.surfaces[i] == s) {
            idx = i;
            break;
        }
    }
    if (idx < 0 || idx == g_state.surface_count - 1) return;
    for (int j = idx; j + 1 < g_state.surface_count; j++) {
        g_state.surfaces[j] = g_state.surfaces[j + 1];
    }
    g_state.surfaces[g_state.surface_count - 1] = s;
}

static void kms_drain_events(void) {
    if (g_state.drm_fd < 0) return;
    struct rk_drm_event_vblank ev;
    struct pollfd pfd = { .fd = g_state.drm_fd, .events = POLLIN, .revents = 0 };
    while (poll(&pfd, 1, 0) > 0 && (pfd.revents & POLLIN)) {
        ssize_t n = read(g_state.drm_fd, &ev, sizeof(ev));
        if (n < (ssize_t)sizeof(ev)) break;
        if (ev.type == 2 /* DRM_EVENT_FLIP_COMPLETE */) {
            g_state.kms_flip_pending = 0;
        }
        pfd.revents = 0;
    }
}

static int on_drm_readable(int fd, uint32_t mask, void *data) {
    (void)fd;
    (void)data;
    if (mask & WL_EVENT_READABLE) {
        kms_drain_events();
    }
    return 0;
}

static int kms_open(void) {
    int fd = open("/dev/dri/card0", O_RDWR | O_CLOEXEC);
    if (fd < 0) return -1;

    struct rk_drm_get_cap cap = { RK_DRM_CAP_DUMB_BUFFER, 0 };
    if (ioctl(fd, RK_DRM_IOCTL_GET_CAP, &cap) != 0 || cap.value == 0) {
        close(fd);
        return -1;
    }
    (void)ioctl(fd, RK_DRM_IOCTL_SET_MASTER, 0);

    uint32_t crtc_id = 0, conn_id = 0, enc_id = 0;
    struct rk_drm_card_res res = {0};
    res.crtc_id_ptr = (uint64_t)(uintptr_t)&crtc_id;
    res.connector_id_ptr = (uint64_t)(uintptr_t)&conn_id;
    res.encoder_id_ptr = (uint64_t)(uintptr_t)&enc_id;
    res.count_crtcs = 1;
    res.count_connectors = 1;
    res.count_encoders = 1;
    if (ioctl(fd, RK_DRM_IOCTL_MODE_GETRESOURCES, &res) != 0 || crtc_id == 0 || conn_id == 0) {
        close(fd);
        return -1;
    }

    struct rk_drm_mode_modeinfo mode = {0};
    struct rk_drm_get_connector conn = {0};
    conn.connector_id = conn_id;
    conn.modes_ptr = (uint64_t)(uintptr_t)&mode;
    conn.count_modes = 1;
    if (ioctl(fd, RK_DRM_IOCTL_MODE_GETCONNECTOR, &conn) != 0 || mode.hdisplay < 320 || mode.vdisplay < 200) {
        close(fd);
        return -1;
    }

    uint32_t w = mode.hdisplay;
    uint32_t h = mode.vdisplay;
    uint32_t handles[2] = {0, 0};
    uint32_t fbs[2] = {0, 0};
    volatile uint32_t *ptrs[2] = {NULL, NULL};
    size_t buf_size = 0;
    uint32_t pitch = 0;

    for (int i = 0; i < 2; i++) {
        struct rk_drm_create_dumb cd = { h, w, 32, 0, 0, 0, 0 };
        if (ioctl(fd, RK_DRM_IOCTL_MODE_CREATE_DUMB, &cd) != 0 || cd.handle == 0) goto fail;
        handles[i] = cd.handle;
        pitch = cd.pitch;
        buf_size = (size_t)cd.size;

        struct rk_drm_map_dumb md = { cd.handle, 0, 0 };
        if (ioctl(fd, RK_DRM_IOCTL_MODE_MAP_DUMB, &md) != 0) goto fail;
        void *p = mmap(NULL, buf_size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, (off_t)md.offset);
        if (p == MAP_FAILED) goto fail;
        ptrs[i] = (volatile uint32_t *)p;
        memset(p, 0, buf_size);

        struct rk_drm_fb_cmd2 fb = {0};
        fb.width = w;
        fb.height = h;
        fb.pixel_format = RK_DRM_FORMAT_XRGB8888;
        fb.handles[0] = cd.handle;
        fb.pitches[0] = cd.pitch;
        if (ioctl(fd, RK_DRM_IOCTL_MODE_ADDFB2, &fb) != 0 || fb.fb_id == 0) goto fail;
        fbs[i] = fb.fb_id;
    }

    struct rk_drm_crtc crtc = {0};
    crtc.set_connectors_ptr = (uint64_t)(uintptr_t)&conn_id;
    crtc.count_connectors = 1;
    crtc.crtc_id = crtc_id;
    crtc.fb_id = fbs[0];
    crtc.mode_valid = 1;
    crtc.mode = mode;
    if (ioctl(fd, RK_DRM_IOCTL_MODE_SETCRTC, &crtc) != 0) goto fail;

    g_state.drm_fd = fd;
    g_state.use_kms = 1;
    g_state.kms_crtc_id = crtc_id;
    g_state.kms_conn_id = conn_id;
    g_state.kms_handles[0] = handles[0];
    g_state.kms_handles[1] = handles[1];
    g_state.kms_fbs[0] = fbs[0];
    g_state.kms_fbs[1] = fbs[1];
    g_state.kms_ptrs[0] = ptrs[0];
    g_state.kms_ptrs[1] = ptrs[1];
    g_state.kms_size = buf_size;
    g_state.kms_back = 1;
    g_state.kms_flip_pending = 0;

    g_state.fb_ptr = ptrs[1];
    g_state.fb_len = buf_size;
    g_state.fb_w = w;
    g_state.fb_h = h;
    g_state.fb_stride_px = (pitch >= w * 4u) ? (pitch / 4u) : w;
    printf("[roket-compositor] Backend: DRM/KMS double-buffered (%ux%u, fb=%u/%u)\n",
           w, h, fbs[0], fbs[1]);
    fflush(stdout);
    return 0;

fail:
    for (int i = 0; i < 2; i++) {
        if (fbs[i]) (void)ioctl(fd, RK_DRM_IOCTL_MODE_RMFB, &fbs[i]);
        if (ptrs[i]) (void)munmap((void *)ptrs[i], buf_size);
        if (handles[i]) (void)ioctl(fd, RK_DRM_IOCTL_MODE_DESTROY_DUMB, &handles[i]);
    }
    (void)ioctl(fd, RK_DRM_IOCTL_DROP_MASTER, 0);
    close(fd);
    return -1;
}

static void fb_open(void) {
    g_state.fb_fd = -1;
    g_state.drm_fd = -1;
    g_state.use_kms = 0;
    g_state.fb_ptr = NULL;
    g_state.fb_w = 640;
    g_state.fb_h = 360;
    g_state.fb_stride_px = 640;

    if (kms_open() == 0) {
        return;
    }

    int fd = open("/dev/fb0", O_RDWR);
    if (fd < 0) return;

    uint32_t vinfo[40];
    memset(vinfo, 0, sizeof(vinfo));
    struct roket_fb_fix_screeninfo finfo;
    memset(&finfo, 0, sizeof(finfo));

    if (ioctl(fd, 0x4600, vinfo) != 0 || ioctl(fd, 0x4602, &finfo) != 0) {
        close(fd);
        return;
    }

    uint32_t xres = vinfo[0];
    uint32_t yres = vinfo[1];
    uint32_t bpp  = vinfo[6];
    if (xres < 320 || yres < 200 || bpp != 32 || finfo.smem_len == 0) {
        close(fd);
        return;
    }

    void *p = mmap(NULL, finfo.smem_len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (p == MAP_FAILED) {
        close(fd);
        return;
    }

    g_state.fb_fd = fd;
    g_state.fb_ptr = (volatile uint32_t *)p;
    g_state.fb_len = finfo.smem_len;
    g_state.fb_w = xres;
    g_state.fb_h = yres;
    g_state.fb_stride_px = (finfo.line_length >= xres * 4u) ? (finfo.line_length / 4u) : xres;
}

static void fb_close(void) {
    if (g_state.drm_ev_src) {
        wl_event_source_remove(g_state.drm_ev_src);
        g_state.drm_ev_src = NULL;
    }
    if (g_state.use_kms && g_state.drm_fd >= 0) {
        for (int i = 0; i < 2; i++) {
            if (g_state.kms_fbs[i]) {
                (void)ioctl(g_state.drm_fd, RK_DRM_IOCTL_MODE_RMFB, &g_state.kms_fbs[i]);
                g_state.kms_fbs[i] = 0;
            }
            if (g_state.kms_ptrs[i]) {
                (void)munmap((void *)g_state.kms_ptrs[i], g_state.kms_size);
                g_state.kms_ptrs[i] = NULL;
            }
            if (g_state.kms_handles[i]) {
                (void)ioctl(g_state.drm_fd, RK_DRM_IOCTL_MODE_DESTROY_DUMB, &g_state.kms_handles[i]);
                g_state.kms_handles[i] = 0;
            }
        }
        (void)ioctl(g_state.drm_fd, RK_DRM_IOCTL_DROP_MASTER, 0);
        close(g_state.drm_fd);
        g_state.drm_fd = -1;
        g_state.use_kms = 0;
        g_state.fb_ptr = NULL;
        return;
    }
    if (g_state.fb_ptr) {
        munmap((void *)g_state.fb_ptr, g_state.fb_len);
        g_state.fb_ptr = NULL;
    }
    if (g_state.fb_fd >= 0) {
        close(g_state.fb_fd);
        g_state.fb_fd = -1;
    }
}

static void draw_rect(volatile uint32_t *fb, uint32_t x, uint32_t y, uint32_t w, uint32_t h, uint32_t color) {
    for (uint32_t dy = 0; dy < h && y + dy < g_state.fb_h; dy++) {
        for (uint32_t dx = 0; dx < w && x + dx < g_state.fb_w; dx++) {
            fb[(y + dy) * g_state.fb_stride_px + (x + dx)] = color;
        }
    }
}

static int has_top_layer_surface(void) {
    for (int i = 0; i < g_state.surface_count; i++) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_LAYER && s->pixels && s->layer >= ZWLR_LAYER_SHELL_V1_LAYER_TOP) {
            return 1;
        }
    }
    return 0;
}

static void draw_desktop_bg(void) {
    if (!g_state.fb_ptr) return;
    volatile uint32_t *fb = g_state.fb_ptr;
    uint32_t bg = 0x001E293Bu;

    draw_rect(fb, 0, 0, g_state.fb_w, g_state.fb_h, bg);
    if (!has_top_layer_surface()) {
        /* Fallback top bar before roket-panel commits its first layer surface */
        draw_rect(fb, 0, 0, g_state.fb_w, 24, 0x00232A34u);
        draw_rect(fb, 0, 23, g_state.fb_w, 1, 0x0038BDF8u);
        draw_rect(fb, 6, 4, 72, 16, 0x00334155u);
        draw_rect(fb, 10, 8, 8, 8, 0x0038BDF8u);
        if (g_state.fb_w > 64) {
            draw_rect(fb, g_state.fb_w - 64, 4, 58, 16, 0x00334155u);
        }
    }
}

static void blit_surface(volatile uint32_t *fb, const struct compositor_surface *s) {
    if (!s || !s->pixels || s->w <= 0 || s->h <= 0) return;
    uint32_t bg = 0x001E293Bu;
    int stride_px = s->stride / 4;
    int is_argb = (s->fmt == WL_SHM_FORMAT_ARGB8888);
    int min_y = (s->role == ROLE_TOPLEVEL) ? 24 : 0;

    for (int y = 0; y < s->h; y++) {
        int dy = s->y + y;
        if (dy < min_y || dy >= (int)g_state.fb_h) continue;
        for (int x = 0; x < s->w; x++) {
            int dx = s->x + x;
            if (dx < 0 || dx >= (int)g_state.fb_w) continue;
            uint32_t src = s->pixels[y * stride_px + x];
            if (is_argb) {
                uint32_t a = (src >> 24) & 0xFFu;
                if (a == 0) continue;
                if (a < 255) {
                    uint32_t dst = fb[dy * (int)g_state.fb_stride_px + dx];
                    uint32_t sr = (src >> 16) & 0xFFu;
                    uint32_t sg = (src >> 8) & 0xFFu;
                    uint32_t sb = src & 0xFFu;
                    uint32_t br = (dst ? (dst >> 16) : (bg >> 16)) & 0xFFu;
                    uint32_t bgc = (dst ? (dst >> 8) : (bg >> 8)) & 0xFFu;
                    uint32_t bb = (dst ? dst : bg) & 0xFFu;
                    uint32_t ia = 255u - a;
                    uint32_t rr = sr + (br * ia) / 255u;
                    uint32_t rg = sg + (bgc * ia) / 255u;
                    uint32_t rb = sb + (bb * ia) / 255u;
                    if (rr > 255) rr = 255;
                    if (rg > 255) rg = 255;
                    if (rb > 255) rb = 255;
                    src = (rr << 16) | (rg << 8) | rb;
                } else {
                    src &= 0x00FFFFFFu;
                }
            } else {
                src &= 0x00FFFFFFu;
            }
            fb[dy * (int)g_state.fb_stride_px + dx] = src;
        }
    }
}

/* 12x16 arrow cursor ('#' = black outline, 'O' = white fill) */
static const char *const CURSOR_GLYPH[16] = {
    "#           ",
    "##          ",
    "#O#         ",
    "#OO#        ",
    "#OOO#       ",
    "#OOOO#      ",
    "#OOOOO#     ",
    "#OOOOOO#    ",
    "#OOOOOOO#   ",
    "#OOOO#####  ",
    "#OO#O#      ",
    "#O# #O#     ",
    "##  #O#     ",
    "#    #O#    ",
    "     #O#    ",
    "      #     ",
};

static void draw_cursor(volatile uint32_t *fb, int cx, int cy) {
    for (int y = 0; y < 16; y++) {
        int py = cy + y;
        if (py < 0 || py >= (int)g_state.fb_h) continue;
        for (int x = 0; x < 12; x++) {
            char ch = CURSOR_GLYPH[y][x];
            if (ch == ' ') continue;
            int px = cx + x;
            if (px < 0 || px >= (int)g_state.fb_w) continue;
            fb[py * (int)g_state.fb_stride_px + px] = (ch == '#') ? 0x00000000u : 0x00FFFFFFu;
        }
    }
}

static void ksurf_open(void) {
    g_state.ksurf_fd = -1;
    g_state.ksurf_buf = NULL;
    g_state.ksurf_cap = 0;
    g_state.ksurf_buttons = 0;
    int fd = open("/dev/roket-surfaces", O_RDWR | O_CLOEXEC);
    if (fd < 0) return;
    size_t cap = 1024 * 1024;
    uint8_t *buf = malloc(cap);
    if (!buf) {
        close(fd);
        return;
    }
    g_state.ksurf_fd = fd;
    g_state.ksurf_buf = buf;
    g_state.ksurf_cap = cap;
}

static void ksurf_close(void) {
    if (g_state.ksurf_fd >= 0) {
        close(g_state.ksurf_fd);
        g_state.ksurf_fd = -1;
    }
    free(g_state.ksurf_buf);
    g_state.ksurf_buf = NULL;
    g_state.ksurf_cap = 0;
}

static void ksurf_inject_pointer(uint32_t buttons, int x, int y) {
    if (g_state.ksurf_fd < 0) return;
    struct {
        uint32_t kind;
        uint32_t arg;
        int32_t x;
        int32_t y;
    } cmd = { 1u, buttons, (int32_t)x, (int32_t)y };
    ssize_t _w = write(g_state.ksurf_fd, &cmd, sizeof(cmd));
    (void)_w;
}

static void blit_kernel_surfaces(volatile uint32_t *fb) {
    if (g_state.ksurf_fd < 0 || !g_state.ksurf_buf) return;
    ssize_t n = pread(g_state.ksurf_fd, g_state.ksurf_buf, g_state.ksurf_cap, 0);
    if (n < 4) return;
    size_t off = 0;
    uint32_t count = 0;
    memcpy(&count, g_state.ksurf_buf + off, 4);
    off += 4;
    for (uint32_t i = 0; i < count && off + 24 <= (size_t)n; i++) {
        uint32_t id = 0, w = 0, h = 0, z = 0;
        int32_t sx = 0, sy = 0;
        memcpy(&id, g_state.ksurf_buf + off, 4);
        memcpy(&sx, g_state.ksurf_buf + off + 4, 4);
        memcpy(&sy, g_state.ksurf_buf + off + 8, 4);
        memcpy(&w, g_state.ksurf_buf + off + 12, 4);
        memcpy(&h, g_state.ksurf_buf + off + 16, 4);
        memcpy(&z, g_state.ksurf_buf + off + 20, 4);
        (void)id; (void)z;
        off += 24;
        size_t px_bytes = (size_t)w * (size_t)h * 4u;
        if (off + px_bytes > (size_t)n) break;
        const uint32_t *src = (const uint32_t *)(g_state.ksurf_buf + off);
        for (uint32_t dy = 0; dy < h; dy++) {
            int py = sy + (int)dy;
            if (py < 0 || py >= (int)g_state.fb_h) continue;
            volatile uint32_t *dst_row = fb + (size_t)py * g_state.fb_stride_px;
            const uint32_t *src_row = src + (size_t)dy * w;
            for (uint32_t dx = 0; dx < w; dx++) {
                int px = sx + (int)dx;
                if (px < 0 || px >= (int)g_state.fb_w) continue;
                dst_row[px] = src_row[dx] & 0x00FFFFFFu;
            }
        }
        off += px_bytes;
    }
}

static void redraw_fb(void) {
    if (!g_state.fb_ptr) return;
    volatile uint32_t *fb = g_state.fb_ptr;

    draw_desktop_bg();

    /* 1. BACKGROUND & BOTTOM layers */
    for (int i = 0; i < g_state.surface_count; i++) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_LAYER && s->layer <= ZWLR_LAYER_SHELL_V1_LAYER_BOTTOM) {
            blit_surface(fb, s);
        }
    }
    /* 2. XDG toplevel windows (back-to-front) */
    for (int i = 0; i < g_state.surface_count; i++) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_TOPLEVEL) {
            blit_surface(fb, s);
        }
    }
    /* 2b. Neutral kernel surfaces (e.g. Win32 PE32+ windows via /dev/roket-surfaces) */
    blit_kernel_surfaces(fb);
    /* 3. TOP & OVERLAY layers */
    for (int i = 0; i < g_state.surface_count; i++) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_LAYER && s->layer >= ZWLR_LAYER_SHELL_V1_LAYER_TOP) {
            blit_surface(fb, s);
        }
    }

    draw_cursor(fb, g_state.pointer_x, g_state.pointer_y);
    if (g_state.use_kms && g_state.drm_fd >= 0) {
        struct rk_drm_page_flip pf = {0};
        pf.crtc_id = g_state.kms_crtc_id;
        pf.fb_id = g_state.kms_fbs[g_state.kms_back];
        pf.flags = RK_DRM_MODE_PAGE_FLIP_EVENT;
        pf.user_data = (uint64_t)(uintptr_t)&g_state;
        g_state.kms_flip_pending = 1;
        if (ioctl(g_state.drm_fd, RK_DRM_IOCTL_MODE_PAGE_FLIP, &pf) != 0) {
            struct rk_drm_crtc crtc = {0};
            crtc.crtc_id = g_state.kms_crtc_id;
            crtc.fb_id = g_state.kms_fbs[g_state.kms_back];
            (void)ioctl(g_state.drm_fd, RK_DRM_IOCTL_MODE_SETCRTC, &crtc);
            g_state.kms_flip_pending = 0;
        } else {
            kms_drain_events();
        }
        g_state.kms_back ^= 1;
        g_state.fb_ptr = g_state.kms_ptrs[g_state.kms_back];
    } else {
        (void)msync((void *)g_state.fb_ptr, g_state.fb_len, MS_SYNC);
    }
}

static struct compositor_surface *surface_at(int px, int py) {
    /* Hit-test in reverse paint order */
    for (int i = g_state.surface_count - 1; i >= 0; i--) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_LAYER && s->layer >= ZWLR_LAYER_SHELL_V1_LAYER_TOP && s->pixels) {
            if (px >= s->x && py >= s->y && px < s->x + s->w && py < s->y + s->h) return s;
        }
    }
    for (int i = g_state.surface_count - 1; i >= 0; i--) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_TOPLEVEL && s->pixels) {
            if (px >= s->x && py >= s->y && px < s->x + s->w && py < s->y + s->h) return s;
        }
    }
    for (int i = g_state.surface_count - 1; i >= 0; i--) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_LAYER && s->layer <= ZWLR_LAYER_SHELL_V1_LAYER_BOTTOM && s->pixels) {
            if (px >= s->x && py >= s->y && px < s->x + s->w && py < s->y + s->h) return s;
        }
    }
    return NULL;
}

static struct compositor_surface *find_top_toplevel(void) {
    for (int i = g_state.surface_count - 1; i >= 0; i--) {
        struct compositor_surface *s = g_state.surfaces[i];
        if (s && s->role == ROLE_TOPLEVEL && s->pixels) return s;
    }
    return NULL;
}

static void pointer_update_focus_and_motion(uint32_t t_ms) {
    struct compositor_surface *target = surface_at(g_state.pointer_x, g_state.pointer_y);
    struct compositor_surface *old = g_state.pointer_focus_surf;

    if (target != old) {
        if (old && old->surface_res) {
            struct wl_resource *op = find_pointer_for_client(old->client);
            if (op) {
                wl_pointer_send_leave(op, next_serial(), old->surface_res);
                if (wl_resource_get_version(op) >= 5) wl_pointer_send_frame(op);
            }
        }
        g_state.pointer_focus_surf = target;
        if (target && target->surface_res) {
            struct wl_resource *np = find_pointer_for_client(target->client);
            if (np) {
                int sx = g_state.pointer_x - target->x;
                int sy = g_state.pointer_y - target->y;
                wl_pointer_send_enter(np, next_serial(), target->surface_res,
                                      wl_fixed_from_int(sx), wl_fixed_from_int(sy));
                if (wl_resource_get_version(np) >= 5) wl_pointer_send_frame(np);
            }
        }
    } else if (target && target->surface_res) {
        struct wl_resource *np = find_pointer_for_client(target->client);
        if (np) {
            int sx = g_state.pointer_x - target->x;
            int sy = g_state.pointer_y - target->y;
            wl_pointer_send_motion(np, t_ms, wl_fixed_from_int(sx), wl_fixed_from_int(sy));
            if (wl_resource_get_version(np) >= 5) wl_pointer_send_frame(np);
        }
    }
}

static void set_kb_focus(struct compositor_surface *new_s) {
    struct compositor_surface *old = g_state.kb_focus_surf;
    if (old == new_s) return;

    if (old && old->surface_res) {
        struct wl_resource *ok = find_keyboard_for_client(old->client);
        if (ok) {
            wl_keyboard_send_leave(ok, next_serial(), old->surface_res);
        }
    }
    g_state.kb_focus_surf = new_s;
    if (new_s && new_s->surface_res) {
        struct wl_resource *nk = find_keyboard_for_client(new_s->client);
        if (nk) {
            struct wl_array keys;
            wl_array_init(&keys);
            wl_keyboard_send_enter(nk, next_serial(), new_s->surface_res, &keys);
            wl_array_release(&keys);
            wl_keyboard_send_modifiers(nk, next_serial(), g_state.mods_depressed, 0, 0, 0);
        }
    }
}

static int on_input_event(int fd, uint32_t mask, void *data) {
    (void)mask;
    (void)data;
    struct input_event ev[16];
    ssize_t n;
    int need_redraw = 0;

    while ((n = read(fd, ev, sizeof(ev))) > 0) {
        int count = (int)(n / (ssize_t)sizeof(ev[0]));
        for (int i = 0; i < count; i++) {
            uint16_t type = ev[i].type;
            uint16_t code = ev[i].code;
            int32_t val = ev[i].value;
            uint32_t t_ms = now_ms();

            if (type == EV_REL || type == EV_ABS) {
                if (type == EV_REL) {
                    if (code == REL_X) g_state.pointer_x += val;
                    else if (code == REL_Y) g_state.pointer_y += val;
                } else {
                    if (code == ABS_X) {
                        g_state.pointer_x = (int)((int64_t)val * (int64_t)(g_state.fb_w - 1) / 32767);
                    } else if (code == ABS_Y) {
                        g_state.pointer_y = (int)((int64_t)val * (int64_t)(g_state.fb_h - 1) / 32767);
                    }
                }
                if (g_state.pointer_x < 0) g_state.pointer_x = 0;
                if (g_state.pointer_y < 0) g_state.pointer_y = 0;
                if (g_state.pointer_x >= (int)g_state.fb_w) g_state.pointer_x = (int)g_state.fb_w - 1;
                if (g_state.pointer_y >= (int)g_state.fb_h) g_state.pointer_y = (int)g_state.fb_h - 1;

                if (g_state.drag_surf) {
                    g_state.drag_surf->x = g_state.pointer_x - g_state.drag_off_x;
                    g_state.drag_surf->y = g_state.pointer_y - g_state.drag_off_y;
                    if (g_state.drag_surf->y < 24) g_state.drag_surf->y = 24;
                } else {
                    pointer_update_focus_and_motion(t_ms);
                    if (!g_state.pointer_focus_surf && g_state.ksurf_fd >= 0) {
                        ksurf_inject_pointer(g_state.ksurf_buttons, g_state.pointer_x, g_state.pointer_y);
                    }
                }
                need_redraw = 1;
            } else if (type == EV_KEY) {
                if (code == BTN_LEFT || code == BTN_RIGHT || code == BTN_MIDDLE) {
                    if (code == BTN_LEFT) {
                        if (val != 0) g_state.ksurf_buttons |= 1u;
                        else g_state.ksurf_buttons &= ~1u;
                    }
                    if (code == BTN_LEFT && val == 0 && g_state.drag_surf) {
                        g_state.drag_surf = NULL;
                    }
                    pointer_update_focus_and_motion(t_ms);
                    struct compositor_surface *focus = g_state.pointer_focus_surf;
                    if (!focus && g_state.ksurf_fd >= 0) {
                        ksurf_inject_pointer(g_state.ksurf_buttons, g_state.pointer_x, g_state.pointer_y);
                        need_redraw = 1;
                    }
                    if (code == BTN_LEFT && val != 0 && focus && focus->role == ROLE_TOPLEVEL) {
                        raise_surface(focus);
                        set_kb_focus(focus);
                        need_redraw = 1;
                    }
                    if (focus) {
                        struct wl_resource *pr = find_pointer_for_client(focus->client);
                        if (pr) {
                            uint32_t state = (val != 0) ? WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED;
                            wl_pointer_send_button(pr, next_serial(), t_ms, code, state);
                            if (wl_resource_get_version(pr) >= 5) wl_pointer_send_frame(pr);
                        }
                    }
                } else if (code < 0x100 && (val == 0 || val == 1)) {
                    if (g_state.demo_mode && code == KEY_ESC && val == 1) {
                        g_state.done = 1;
                        return 0;
                    }
                    uint32_t mod_bit = 0;
                    if (code == KEY_LEFTSHIFT || code == KEY_RIGHTSHIFT) mod_bit = 1u;
                    else if (code == KEY_LEFTCTRL || code == KEY_RIGHTCTRL) mod_bit = 4u;
                    else if (code == KEY_LEFTALT || code == KEY_RIGHTALT) mod_bit = 8u;
                    if (mod_bit) {
                        if (val) g_state.mods_depressed |= mod_bit;
                        else g_state.mods_depressed &= ~mod_bit;
                    }
                    if (!g_state.kb_focus_surf) {
                        struct compositor_surface *top = find_top_toplevel();
                        if (top) set_kb_focus(top);
                    }
                    if (g_state.kb_focus_surf) {
                        struct wl_resource *kr = find_keyboard_for_client(g_state.kb_focus_surf->client);
                        if (kr) {
                            if (mod_bit) {
                                wl_keyboard_send_modifiers(kr, next_serial(),
                                                           g_state.mods_depressed, 0, 0, 0);
                            }
                            uint32_t state = val ? WL_KEYBOARD_KEY_STATE_PRESSED : WL_KEYBOARD_KEY_STATE_RELEASED;
                            wl_keyboard_send_key(kr, next_serial(), t_ms, code, state);
                        }
                    }
                }
            }
        }
    }

    if (need_redraw) {
        redraw_fb();
    }
    return 0;
}

static void open_input_devices(void) {
    const char *paths[] = { "/dev/input/event0", "/dev/input/event1", "/dev/input/event2" };
    for (size_t i = 0; i < sizeof(paths) / sizeof(paths[0]) && g_state.input_count < MAX_INPUT_FDS; i++) {
        int fd = open(paths[i], O_RDONLY | O_NONBLOCK | O_CLOEXEC);
        if (fd < 0) continue;
        struct wl_event_source *src = wl_event_loop_add_fd(g_state.loop, fd, WL_EVENT_READABLE, on_input_event, NULL);
        if (!src) {
            close(fd);
            continue;
        }
        g_state.input_fds[g_state.input_count] = fd;
        g_state.input_srcs[g_state.input_count] = src;
        g_state.input_count++;
    }
}

static void close_input_devices(void) {
    for (int i = 0; i < g_state.input_count; i++) {
        if (g_state.input_srcs[i]) wl_event_source_remove(g_state.input_srcs[i]);
        if (g_state.input_fds[i] >= 0) close(g_state.input_fds[i]);
    }
    g_state.input_count = 0;
}

/* ---- wl_region ---- */
static void region_destroy(struct wl_client *client, struct wl_resource *resource) {
    (void)client;
    wl_resource_destroy(resource);
}
static void region_noop(struct wl_client *client, struct wl_resource *resource,
                        int32_t x, int32_t y, int32_t w, int32_t h) {
    (void)client; (void)resource; (void)x; (void)y; (void)w; (void)h;
}
static const struct wl_region_interface g_region_impl = {
    .destroy = region_destroy,
    .add = region_noop,
    .subtract = region_noop,
};

/* ---- xdg_toplevel ---- */
static void send_toplevel_configure(struct compositor_surface *s) {
    if (!s->xdg_surface_res || !s->xdg_toplevel_res) return;
    struct wl_array states;
    wl_array_init(&states);
    uint32_t *st = wl_array_add(&states, sizeof(uint32_t));
    if (st) *st = XDG_TOPLEVEL_STATE_ACTIVATED;
    xdg_toplevel_send_configure(s->xdg_toplevel_res, 0, 0, &states);
    wl_array_release(&states);
    xdg_surface_send_configure(s->xdg_surface_res, next_serial());
    s->configured = 1;
}

static void toplevel_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void toplevel_set_parent(struct wl_client *c, struct wl_resource *r, struct wl_resource *p) {
    (void)c; (void)r; (void)p;
}
static void toplevel_set_title(struct wl_client *c, struct wl_resource *r, const char *t) {
    (void)c; (void)r; (void)t;
}
static void toplevel_set_app_id(struct wl_client *c, struct wl_resource *r, const char *id) {
    (void)c; (void)r; (void)id;
}
static void toplevel_show_window_menu(struct wl_client *c, struct wl_resource *r,
                                      struct wl_resource *seat, uint32_t serial, int32_t x, int32_t y) {
    (void)c; (void)r; (void)seat; (void)serial; (void)x; (void)y;
}
static void toplevel_move(struct wl_client *c, struct wl_resource *r, struct wl_resource *seat, uint32_t ser) {
    (void)c; (void)seat; (void)ser;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s && s->role == ROLE_TOPLEVEL) {
        raise_surface(s);
        g_state.drag_surf = s;
        g_state.drag_off_x = g_state.pointer_x - s->x;
        g_state.drag_off_y = g_state.pointer_y - s->y;
    }
}
static void toplevel_resize(struct wl_client *c, struct wl_resource *r, struct wl_resource *seat, uint32_t s, uint32_t e) {
    (void)c; (void)r; (void)seat; (void)s; (void)e;
}
static void toplevel_set_size(struct wl_client *c, struct wl_resource *r, int32_t w, int32_t h) {
    (void)c; (void)r; (void)w; (void)h;
}
static void toplevel_noop(struct wl_client *c, struct wl_resource *r) {
    (void)c; (void)r;
}
static void toplevel_set_fullscreen(struct wl_client *c, struct wl_resource *r, struct wl_resource *o) {
    (void)c; (void)r; (void)o;
}

static void toplevel_set_maximized(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (!s || !s->xdg_surface_res || !s->xdg_toplevel_res) return;
    if (!s->maximized) {
        s->saved_x = s->x;
        s->saved_y = s->y;
        s->maximized = 1;
    }
    s->x = 0;
    s->y = 24;
    struct wl_array states;
    wl_array_init(&states);
    uint32_t *st1 = wl_array_add(&states, sizeof(uint32_t));
    if (st1) *st1 = XDG_TOPLEVEL_STATE_ACTIVATED;
    uint32_t *st2 = wl_array_add(&states, sizeof(uint32_t));
    if (st2) *st2 = XDG_TOPLEVEL_STATE_MAXIMIZED;
    int32_t mw = (int32_t)g_state.fb_w;
    int32_t mh = (int32_t)(g_state.fb_h > 24 ? g_state.fb_h - 24 : g_state.fb_h);
    xdg_toplevel_send_configure(s->xdg_toplevel_res, mw, mh, &states);
    wl_array_release(&states);
    xdg_surface_send_configure(s->xdg_surface_res, next_serial());
}
static void toplevel_unset_maximized(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (!s || !s->xdg_surface_res || !s->xdg_toplevel_res) return;
    if (s->maximized) {
        s->x = s->saved_x;
        s->y = s->saved_y;
        s->maximized = 0;
    }
    send_toplevel_configure(s);
}

static const struct xdg_toplevel_interface g_toplevel_impl = {
    .destroy = toplevel_destroy,
    .set_parent = toplevel_set_parent,
    .set_title = toplevel_set_title,
    .set_app_id = toplevel_set_app_id,
    .show_window_menu = toplevel_show_window_menu,
    .move = toplevel_move,
    .resize = toplevel_resize,
    .set_max_size = toplevel_set_size,
    .set_min_size = toplevel_set_size,
    .set_maximized = toplevel_set_maximized,
    .unset_maximized = toplevel_unset_maximized,
    .set_fullscreen = toplevel_set_fullscreen,
    .unset_fullscreen = toplevel_noop,
    .set_minimized = toplevel_noop,
};

/* ---- xdg_positioner ---- */
static void pos_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void pos_set_size(struct wl_client *c, struct wl_resource *r, int32_t w, int32_t h) {
    (void)c; (void)r; (void)w; (void)h;
}
static void pos_set_anchor_rect(struct wl_client *c, struct wl_resource *r,
                                int32_t x, int32_t y, int32_t w, int32_t h) {
    (void)c; (void)r; (void)x; (void)y; (void)w; (void)h;
}
static void pos_set_uint(struct wl_client *c, struct wl_resource *r, uint32_t v) {
    (void)c; (void)r; (void)v;
}
static void pos_set_offset(struct wl_client *c, struct wl_resource *r, int32_t x, int32_t y) {
    (void)c; (void)r; (void)x; (void)y;
}
static const struct xdg_positioner_interface g_positioner_impl = {
    .destroy = pos_destroy,
    .set_size = pos_set_size,
    .set_anchor_rect = pos_set_anchor_rect,
    .set_anchor = pos_set_uint,
    .set_gravity = pos_set_uint,
    .set_constraint_adjustment = pos_set_uint,
    .set_offset = pos_set_offset,
};

/* ---- xdg_popup ---- */
static void xdg_popup_destroy_cb(struct wl_resource *r) {
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s && s->xdg_popup_res == r) s->xdg_popup_res = NULL;
}
static void popup_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void popup_grab(struct wl_client *c, struct wl_resource *r,
                       struct wl_resource *seat, uint32_t serial) {
    (void)c; (void)r; (void)seat; (void)serial;
}
static const struct xdg_popup_interface g_popup_impl = {
    .destroy = popup_destroy,
    .grab = popup_grab,
};

/* ---- xdg_surface ---- */
static void xdg_surface_destroy_cb(struct wl_resource *r) {
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s && s->xdg_surface_res == r) s->xdg_surface_res = NULL;
}
static void xdg_toplevel_destroy_cb(struct wl_resource *r) {
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s && s->xdg_toplevel_res == r) s->xdg_toplevel_res = NULL;
}
static void xdg_surface_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void xdg_surface_get_toplevel(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    struct compositor_surface *s = wl_resource_get_user_data(r);
    struct wl_resource *tl = wl_resource_create(c, &xdg_toplevel_interface, wl_resource_get_version(r), id);
    if (!tl) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(tl, &g_toplevel_impl, s, xdg_toplevel_destroy_cb);
    if (s) {
        s->role = ROLE_TOPLEVEL;
        s->xdg_toplevel_res = tl;
        send_toplevel_configure(s);
    }
}
static void xdg_surface_get_popup(struct wl_client *c, struct wl_resource *r, uint32_t id,
                                  struct wl_resource *parent, struct wl_resource *pos) {
    (void)parent;
    (void)pos;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    struct wl_resource *popup = wl_resource_create(c, &xdg_popup_interface, wl_resource_get_version(r), id);
    if (!popup) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(popup, &g_popup_impl, s, xdg_popup_destroy_cb);
    if (s) {
        s->xdg_popup_res = popup;
        xdg_popup_send_configure(popup, 0, 0, 200, 80);
        xdg_surface_send_configure(r, next_serial());
    }
}
static void xdg_surface_set_window_geometry(struct wl_client *c, struct wl_resource *r,
                                            int32_t x, int32_t y, int32_t w, int32_t h) {
    (void)c; (void)r; (void)x; (void)y; (void)w; (void)h;
}
static void xdg_surface_ack_configure(struct wl_client *c, struct wl_resource *r, uint32_t serial) {
    (void)c; (void)r; (void)serial;
}

static const struct xdg_surface_interface g_xdg_surface_impl = {
    .destroy = xdg_surface_destroy,
    .get_toplevel = xdg_surface_get_toplevel,
    .get_popup = xdg_surface_get_popup,
    .set_window_geometry = xdg_surface_set_window_geometry,
    .ack_configure = xdg_surface_ack_configure,
};

/* ---- xdg_wm_base ---- */
static void wm_base_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void wm_base_create_positioner(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    struct wl_resource *p = wl_resource_create(c, &xdg_positioner_interface, wl_resource_get_version(r), id);
    if (!p) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(p, &g_positioner_impl, NULL, NULL);
}
static void wm_base_get_xdg_surface(struct wl_client *c, struct wl_resource *r, uint32_t id,
                                    struct wl_resource *surface_res) {
    struct compositor_surface *s = wl_resource_get_user_data(surface_res);
    struct wl_resource *xs = wl_resource_create(c, &xdg_surface_interface, wl_resource_get_version(r), id);
    if (!xs) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(xs, &g_xdg_surface_impl, s, xdg_surface_destroy_cb);
    if (s) s->xdg_surface_res = xs;
}
static void wm_base_pong(struct wl_client *c, struct wl_resource *r, uint32_t serial) {
    (void)c; (void)r; (void)serial;
}

static const struct xdg_wm_base_interface g_wm_base_impl = {
    .destroy = wm_base_destroy,
    .create_positioner = wm_base_create_positioner,
    .get_xdg_surface = wm_base_get_xdg_surface,
    .pong = wm_base_pong,
};

static void bind_wm_base(struct wl_client *c, void *data, uint32_t version, uint32_t id) {
    (void)data;
    (void)version;
    struct wl_resource *r = wl_resource_create(c, &xdg_wm_base_interface, 1, id);
    if (!r) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(r, &g_wm_base_impl, NULL, NULL);
}

/* ---- zwlr_layer_shell_v1 ---- */
static void send_layer_configure(struct compositor_surface *s) {
    if (!s || !s->layer_surface_res) return;
    uint32_t cfg_w = (s->req_w > 0) ? s->req_w : g_state.fb_w;
    uint32_t cfg_h = (s->req_h > 0) ? s->req_h :
        (((s->anchor & ZWLR_LAYER_SURFACE_V1_ANCHOR_TOP) &&
          (s->anchor & ZWLR_LAYER_SURFACE_V1_ANCHOR_BOTTOM)) ? g_state.fb_h : 24u);
    zwlr_layer_surface_v1_send_configure(s->layer_surface_res, next_serial(), cfg_w, cfg_h);
    s->configured = 1;
}

static void position_layer_surface(struct compositor_surface *s) {
    int x = ((int)g_state.fb_w - s->w) / 2;
    int y = ((int)g_state.fb_h - s->h) / 2;
    if (s->anchor & ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT) {
        x = s->m_left;
    } else if (s->anchor & ZWLR_LAYER_SURFACE_V1_ANCHOR_RIGHT) {
        x = (int)g_state.fb_w - s->w - s->m_right;
    }
    if (s->anchor & ZWLR_LAYER_SURFACE_V1_ANCHOR_TOP) {
        y = s->m_top;
    } else if (s->anchor & ZWLR_LAYER_SURFACE_V1_ANCHOR_BOTTOM) {
        y = (int)g_state.fb_h - s->h - s->m_bottom;
    }
    s->x = x;
    s->y = y;
    s->pos_init = 1;
}

static void layer_surf_set_size(struct wl_client *c, struct wl_resource *r, uint32_t w, uint32_t h) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s) {
        s->req_w = w;
        s->req_h = h;
    }
}
static void layer_surf_set_anchor(struct wl_client *c, struct wl_resource *r, uint32_t anchor) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s) s->anchor = anchor;
}
static void layer_surf_set_exclusive_zone(struct wl_client *c, struct wl_resource *r, int32_t zone) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s) s->exclusive_zone = zone;
}
static void layer_surf_set_margin(struct wl_client *c, struct wl_resource *r,
                                  int32_t top, int32_t right, int32_t bottom, int32_t left) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s) {
        s->m_top = top;
        s->m_right = right;
        s->m_bottom = bottom;
        s->m_left = left;
    }
}
static void layer_surf_set_kb_interactivity(struct wl_client *c, struct wl_resource *r, uint32_t mode) {
    (void)c; (void)r; (void)mode;
}
static void layer_surf_get_popup(struct wl_client *c, struct wl_resource *r, struct wl_resource *popup) {
    (void)c; (void)r; (void)popup;
}
static void layer_surf_ack_configure(struct wl_client *c, struct wl_resource *r, uint32_t serial) {
    (void)c; (void)r; (void)serial;
}
static void layer_surf_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void layer_surf_set_layer(struct wl_client *c, struct wl_resource *r, uint32_t layer) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s) s->layer = layer;
}

static const struct zwlr_layer_surface_v1_interface g_layer_surf_impl = {
    .set_size = layer_surf_set_size,
    .set_anchor = layer_surf_set_anchor,
    .set_exclusive_zone = layer_surf_set_exclusive_zone,
    .set_margin = layer_surf_set_margin,
    .set_keyboard_interactivity = layer_surf_set_kb_interactivity,
    .get_popup = layer_surf_get_popup,
    .ack_configure = layer_surf_ack_configure,
    .destroy = layer_surf_destroy,
    .set_layer = layer_surf_set_layer,
};

static void layer_surface_destroy_cb(struct wl_resource *r) {
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s && s->layer_surface_res == r) s->layer_surface_res = NULL;
}

static void layer_shell_get_layer_surface(struct wl_client *c, struct wl_resource *r,
                                          uint32_t id, struct wl_resource *surface_res,
                                          struct wl_resource *output_res, uint32_t layer,
                                          const char *ns) {
    (void)output_res;
    (void)ns;
    struct compositor_surface *s = wl_resource_get_user_data(surface_res);
    struct wl_resource *ls = wl_resource_create(c, &zwlr_layer_surface_v1_interface,
                                                wl_resource_get_version(r), id);
    if (!ls) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(ls, &g_layer_surf_impl, s, layer_surface_destroy_cb);
    if (s) {
        s->role = ROLE_LAYER;
        s->layer = layer;
        s->layer_surface_res = ls;
    }
}

static void layer_shell_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}

static const struct zwlr_layer_shell_v1_interface g_layer_shell_impl = {
    .get_layer_surface = layer_shell_get_layer_surface,
    .destroy = layer_shell_destroy,
};

static void bind_layer_shell(struct wl_client *c, void *data, uint32_t version, uint32_t id) {
    (void)data;
    uint32_t v = (version > 4) ? 4 : version;
    struct wl_resource *r = wl_resource_create(c, &zwlr_layer_shell_v1_interface, v, id);
    if (!r) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(r, &g_layer_shell_impl, NULL, NULL);
}

/* ---- wl_surface ---- */
static void surface_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void surface_attach(struct wl_client *c, struct wl_resource *r,
                           struct wl_resource *buf, int32_t x, int32_t y) {
    (void)c; (void)x; (void)y;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (s) s->pending_buffer = buf;
}
static void surface_damage(struct wl_client *c, struct wl_resource *r,
                           int32_t x, int32_t y, int32_t w, int32_t h) {
    (void)c; (void)r; (void)x; (void)y; (void)w; (void)h;
}
static void surface_frame(struct wl_client *c, struct wl_resource *r, uint32_t cb_id) {
    struct compositor_surface *s = wl_resource_get_user_data(r);
    struct wl_resource *cb = wl_resource_create(c, &wl_callback_interface, 1, cb_id);
    if (!cb) {
        wl_client_post_no_memory(c);
        return;
    }
    if (s) s->pending_frame_cb = cb;
}
static void surface_set_region(struct wl_client *c, struct wl_resource *r, struct wl_resource *reg) {
    (void)c; (void)r; (void)reg;
}

static void check_test_done(void) {
    if (g_state.test_mode && g_state.layer_committed >= 1 && g_state.toplevel_frames >= 2) {
        g_state.done = 1;
    }
}

static void surface_commit(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (!s) return;

    if (!s->pending_buffer) {
        if (!s->configured) {
            if (s->role == ROLE_TOPLEVEL && s->xdg_toplevel_res) {
                send_toplevel_configure(s);
            } else if (s->role == ROLE_LAYER && s->layer_surface_res) {
                send_layer_configure(s);
            }
        }
    } else if (s->role == ROLE_NONE) {
        /* Cursor or helper surface commit: release cleanly without affecting desktop surfaces. */
        struct wl_resource *buf = s->pending_buffer;
        s->pending_buffer = NULL;
        wl_buffer_send_release(buf);
    } else {
        struct wl_resource *buf = s->pending_buffer;
        s->pending_buffer = NULL;
        struct wl_shm_buffer *shm = wl_shm_buffer_get(buf);
        if (shm) {
            int w = wl_shm_buffer_get_width(shm);
            int h = wl_shm_buffer_get_height(shm);
            int stride = wl_shm_buffer_get_stride(shm);
            uint32_t fmt = wl_shm_buffer_get_format(shm);
            wl_shm_buffer_begin_access(shm);
            const uint32_t *pixels = wl_shm_buffer_get_data(shm);
            size_t nonzero = 0;
            int stride_px = stride / 4;
            if (pixels && w > 0 && h > 0 && stride > 0) {
                size_t total_bytes = (size_t)stride * (size_t)h;
                size_t old_bytes = (size_t)s->stride * (size_t)s->h;
                if (!s->pixels || total_bytes != old_bytes) {
                    uint32_t *np = realloc(s->pixels, total_bytes);
                    if (np) s->pixels = np;
                }
                if (s->pixels) {
                    memcpy(s->pixels, pixels, total_bytes);
                    s->w = w;
                    s->h = h;
                    s->stride = stride;
                    s->fmt = fmt;
                    if (s->role == ROLE_LAYER) {
                        position_layer_surface(s);
                    } else if (!s->pos_init) {
                        int cascade = (g_state.toplevel_spawned % 4) * 20;
                        g_state.toplevel_spawned++;
                        s->x = ((int)g_state.fb_w - w) / 2 + cascade;
                        if (s->x < 0) s->x = 0;
                        s->y = 32 + cascade;
                        if (s->y + h > (int)g_state.fb_h && (int)g_state.fb_h > h) {
                            s->y = (int)g_state.fb_h - h;
                        }
                        s->pos_init = 1;
                    }
                }
                for (int y = 0; y < h; y++) {
                    for (int x = 0; x < w; x++) {
                        if ((pixels[y * stride_px + x] & 0x00FFFFFFu) != 0) {
                            nonzero++;
                        }
                    }
                }
                redraw_fb();
            }
            wl_shm_buffer_end_access(shm);

            if (nonzero > 0) {
                if (s->role == ROLE_LAYER) {
                    int first_layer = (g_state.layer_committed == 0);
                    g_state.layer_committed++;
                    g_state.layer_w = w;
                    g_state.layer_h = h;
                    if (g_state.demo_mode && first_layer) {
                        printf("[roket-compositor] Layer-shell panel mapped (%dx%d).\n", w, h);
                        fflush(stdout);
                    }
                    check_test_done();
                } else if (s->role == ROLE_TOPLEVEL) {
                    int first_tl = (g_state.toplevel_frames == 0);
                    g_state.toplevel_frames++;
                    g_state.toplevel_w = w;
                    g_state.toplevel_h = h;
                    g_state.toplevel_nonzero_px = nonzero;
                    if (first_tl) {
                        raise_surface(s);
                        set_kb_focus(s);
                        pointer_update_focus_and_motion(now_ms());
                    }
                    if (g_state.demo_mode && first_tl) {
                        printf("[roket-compositor] GTK 3.24 window rendered (%dx%d, %zu px, input=%d devs). Press ESC or Ctrl+C to exit.\n",
                               w, h, nonzero, g_state.input_count);
                        fflush(stdout);
                    }
                    if (g_state.test_mode) {
                        if (first_tl && !g_state.input_sent) {
                            uint32_t t = now_ms();
                            g_state.input_sent = 1;
                            g_state.input_sent_ms = t;
                            g_state.pointer_x = s->x + w / 2;
                            g_state.pointer_y = s->y + h / 2;
                            pointer_update_focus_and_motion(t);
                            struct wl_resource *kr = find_keyboard_for_client(s->client);
                            if (kr) {
                                set_kb_focus(s);
                                wl_keyboard_send_key(kr, next_serial(), t, KEY_A, WL_KEYBOARD_KEY_STATE_PRESSED);
                                wl_keyboard_send_key(kr, next_serial(), t + 10, KEY_A, WL_KEYBOARD_KEY_STATE_RELEASED);
                            }
                        }
                        check_test_done();
                    }
                }
            }
        }
        wl_buffer_send_release(buf);
    }

    if (s->pending_frame_cb) {
        struct wl_resource *cb = s->pending_frame_cb;
        s->pending_frame_cb = NULL;
        wl_callback_send_done(cb, now_ms());
        wl_resource_destroy(cb);
    }
}
static void surface_set_buffer_transform(struct wl_client *c, struct wl_resource *r, int32_t t) {
    (void)c; (void)r; (void)t;
}
static void surface_set_buffer_scale(struct wl_client *c, struct wl_resource *r, int32_t s) {
    (void)c; (void)r; (void)s;
}
static void surface_damage_buffer(struct wl_client *c, struct wl_resource *r,
                                  int32_t x, int32_t y, int32_t w, int32_t h) {
    (void)c; (void)r; (void)x; (void)y; (void)w; (void)h;
}

static const struct wl_surface_interface g_surface_impl = {
    .destroy = surface_destroy,
    .attach = surface_attach,
    .damage = surface_damage,
    .frame = surface_frame,
    .set_opaque_region = surface_set_region,
    .set_input_region = surface_set_region,
    .commit = surface_commit,
    .set_buffer_transform = surface_set_buffer_transform,
    .set_buffer_scale = surface_set_buffer_scale,
    .damage_buffer = surface_damage_buffer,
};

static void surface_destroy_cb(struct wl_resource *r) {
    struct compositor_surface *s = wl_resource_get_user_data(r);
    if (!s) return;
    if (s->xdg_popup_res) wl_resource_set_user_data(s->xdg_popup_res, NULL);
    if (s->xdg_toplevel_res) wl_resource_set_user_data(s->xdg_toplevel_res, NULL);
    if (s->xdg_surface_res) wl_resource_set_user_data(s->xdg_surface_res, NULL);
    if (s->layer_surface_res) wl_resource_set_user_data(s->layer_surface_res, NULL);
    remove_surface(s);
    if (g_state.pointer_focus_surf == s) g_state.pointer_focus_surf = NULL;
    if (g_state.kb_focus_surf == s) g_state.kb_focus_surf = NULL;
    if (g_state.drag_surf == s) g_state.drag_surf = NULL;
    free(s->pixels);
    free(s);
    if (!g_state.done) redraw_fb();
}

/* ---- wl_compositor ---- */
static void comp_create_surface(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    struct wl_resource *sr = wl_resource_create(c, &wl_surface_interface, wl_resource_get_version(r), id);
    if (!sr) {
        wl_client_post_no_memory(c);
        return;
    }
    struct compositor_surface *s = calloc(1, sizeof(*s));
    if (!s) {
        wl_resource_destroy(sr);
        wl_client_post_no_memory(c);
        return;
    }
    s->client = c;
    s->surface_res = sr;
    s->role = ROLE_NONE;
    add_surface(s);
    wl_resource_set_implementation(sr, &g_surface_impl, s, surface_destroy_cb);
}
static void comp_create_region(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    struct wl_resource *rr = wl_resource_create(c, &wl_region_interface, wl_resource_get_version(r), id);
    if (!rr) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(rr, &g_region_impl, NULL, NULL);
}
static const struct wl_compositor_interface g_comp_impl = {
    .create_surface = comp_create_surface,
    .create_region = comp_create_region,
};
static void bind_compositor(struct wl_client *c, void *data, uint32_t version, uint32_t id) {
    (void)data;
    uint32_t v = (version > 4) ? 4 : version;
    struct wl_resource *r = wl_resource_create(c, &wl_compositor_interface, v, id);
    if (!r) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(r, &g_comp_impl, NULL, NULL);
}

/* ---- wl_output ---- */
static void output_release(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static const struct wl_output_interface g_output_impl = {
    .release = output_release,
};
static void bind_output(struct wl_client *c, void *data, uint32_t version, uint32_t id) {
    (void)data;
    uint32_t v = (version > 2) ? 2 : version;
    struct wl_resource *r = wl_resource_create(c, &wl_output_interface, v, id);
    if (!r) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(r, &g_output_impl, NULL, NULL);
    wl_output_send_geometry(r, 0, 0, 300, 170, WL_OUTPUT_SUBPIXEL_UNKNOWN,
                            "roket", "virtio-gpu", WL_OUTPUT_TRANSFORM_NORMAL);
    wl_output_send_mode(r, WL_OUTPUT_MODE_CURRENT | WL_OUTPUT_MODE_PREFERRED,
                        (int32_t)g_state.fb_w, (int32_t)g_state.fb_h, 60000);
    if (v >= 2) {
        wl_output_send_scale(r, 1);
        wl_output_send_done(r);
    }
}

/* ---- wl_pointer, wl_keyboard & wl_seat ---- */
static void pointer_destroy_cb(struct wl_resource *r) {
    for (int i = 0; i < MAX_CLIENTS; i++) {
        if (g_state.pointer_res[i] == r) g_state.pointer_res[i] = NULL;
    }
}
static void pointer_set_cursor(struct wl_client *c, struct wl_resource *r,
                               uint32_t serial, struct wl_resource *surf, int32_t hx, int32_t hy) {
    (void)c; (void)r; (void)serial; (void)surf; (void)hx; (void)hy;
}
static void pointer_release(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static const struct wl_pointer_interface g_pointer_impl = {
    .set_cursor = pointer_set_cursor,
    .release = pointer_release,
};

static void keyboard_destroy_cb(struct wl_resource *r) {
    for (int i = 0; i < MAX_CLIENTS; i++) {
        if (g_state.keyboard_res[i] == r) g_state.keyboard_res[i] = NULL;
    }
}
static void keyboard_release(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static const struct wl_keyboard_interface g_keyboard_impl = {
    .release = keyboard_release,
};

static void send_xkb_keymap(struct wl_resource *kb) {
    struct xkb_context *ctx = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
    if (!ctx) return;
    struct xkb_rule_names names = {
        .rules = "evdev",
        .model = "pc105",
        .layout = "us",
        .variant = "",
        .options = "",
    };
    struct xkb_keymap *keymap = xkb_keymap_new_from_names(ctx, &names, XKB_KEYMAP_COMPILE_NO_FLAGS);
    if (!keymap) {
        xkb_context_unref(ctx);
        return;
    }
    char *str = xkb_keymap_get_as_string(keymap, XKB_KEYMAP_FORMAT_TEXT_V1);
    if (str) {
        size_t len = strlen(str) + 1;
        int fd = memfd_create("roket-keymap", MFD_CLOEXEC);
        if (fd >= 0) {
            if (ftruncate(fd, (off_t)len) == 0 && write(fd, str, len) == (ssize_t)len) {
                wl_keyboard_send_keymap(kb, WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1, fd, (uint32_t)len);
            }
            close(fd);
        }
        free(str);
    }
    xkb_keymap_unref(keymap);
    xkb_context_unref(ctx);
}

static void seat_get_pointer(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    struct wl_resource *pr = wl_resource_create(c, &wl_pointer_interface, wl_resource_get_version(r), id);
    if (!pr) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(pr, &g_pointer_impl, NULL, pointer_destroy_cb);
    for (int i = 0; i < MAX_CLIENTS; i++) {
        if (!g_state.pointer_res[i]) {
            g_state.pointer_res[i] = pr;
            break;
        }
    }
}
static void seat_get_keyboard(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    uint32_t v = wl_resource_get_version(r);
    struct wl_resource *kr = wl_resource_create(c, &wl_keyboard_interface, v, id);
    if (!kr) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(kr, &g_keyboard_impl, NULL, keyboard_destroy_cb);
    for (int i = 0; i < MAX_CLIENTS; i++) {
        if (!g_state.keyboard_res[i]) {
            g_state.keyboard_res[i] = kr;
            break;
        }
    }
    if (v >= 4) {
        wl_keyboard_send_repeat_info(kr, 25, 400);
    }
    send_xkb_keymap(kr);
}
static void seat_get_touch(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    (void)c; (void)r; (void)id;
}
static void seat_release(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static const struct wl_seat_interface g_seat_impl = {
    .get_pointer = seat_get_pointer,
    .get_keyboard = seat_get_keyboard,
    .get_touch = seat_get_touch,
    .release = seat_release,
};
static void bind_seat(struct wl_client *c, void *data, uint32_t version, uint32_t id) {
    (void)data;
    uint32_t v = (version > 4) ? 4 : version;
    struct wl_resource *r = wl_resource_create(c, &wl_seat_interface, v, id);
    if (!r) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(r, &g_seat_impl, NULL, NULL);
    wl_seat_send_capabilities(r, WL_SEAT_CAPABILITY_POINTER | WL_SEAT_CAPABILITY_KEYBOARD);
    if (v >= 2) wl_seat_send_name(r, "seat0");
}

/* ---- wl_data_device_manager (required by GTK3 before binding wl_seat) ---- */
static void data_source_offer(struct wl_client *c, struct wl_resource *r, const char *mime) {
    (void)c; (void)r; (void)mime;
}
static void data_source_destroy(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static void data_source_set_actions(struct wl_client *c, struct wl_resource *r, uint32_t actions) {
    (void)c; (void)r; (void)actions;
}
static const struct wl_data_source_interface g_data_source_impl = {
    .offer = data_source_offer,
    .destroy = data_source_destroy,
    .set_actions = data_source_set_actions,
};

static void data_device_start_drag(struct wl_client *c, struct wl_resource *r,
                                   struct wl_resource *src, struct wl_resource *origin,
                                   struct wl_resource *icon, uint32_t serial) {
    (void)c; (void)r; (void)src; (void)origin; (void)icon; (void)serial;
}
static void data_device_set_selection(struct wl_client *c, struct wl_resource *r,
                                      struct wl_resource *src, uint32_t serial) {
    (void)c; (void)r; (void)src; (void)serial;
}
static void data_device_release(struct wl_client *c, struct wl_resource *r) {
    (void)c;
    wl_resource_destroy(r);
}
static const struct wl_data_device_interface g_data_device_impl = {
    .start_drag = data_device_start_drag,
    .set_selection = data_device_set_selection,
    .release = data_device_release,
};

static void ddm_create_data_source(struct wl_client *c, struct wl_resource *r, uint32_t id) {
    struct wl_resource *ds = wl_resource_create(c, &wl_data_source_interface, wl_resource_get_version(r), id);
    if (!ds) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(ds, &g_data_source_impl, NULL, NULL);
}
static void ddm_get_data_device(struct wl_client *c, struct wl_resource *r, uint32_t id,
                                struct wl_resource *seat) {
    (void)seat;
    struct wl_resource *dd = wl_resource_create(c, &wl_data_device_interface, wl_resource_get_version(r), id);
    if (!dd) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(dd, &g_data_device_impl, NULL, NULL);
}
static const struct wl_data_device_manager_interface g_ddm_impl = {
    .create_data_source = ddm_create_data_source,
    .get_data_device = ddm_get_data_device,
};
static void bind_data_device_manager(struct wl_client *c, void *data, uint32_t version, uint32_t id) {
    (void)data;
    uint32_t v = (version > 3) ? 3 : version;
    struct wl_resource *r = wl_resource_create(c, &wl_data_device_manager_interface, v, id);
    if (!r) {
        wl_client_post_no_memory(c);
        return;
    }
    wl_resource_set_implementation(r, &g_ddm_impl, NULL, NULL);
}

static void stop_child(pid_t *pid_ptr) {
    pid_t pid = *pid_ptr;
    if (pid <= 0) return;
    *pid_ptr = -1;
    int status = 0;
    if (waitpid(pid, &status, WNOHANG) == pid) return;
    kill(pid, SIGTERM);
    for (int i = 0; i < 20; i++) {
        if (waitpid(pid, &status, WNOHANG) == pid) return;
        usleep(50000);
    }
    kill(pid, SIGKILL);
    waitpid(pid, &status, 0);
}

static pid_t spawn_client(const char *bin_path) {
    pid_t pid = fork();
    if (pid < 0) return -1;
    if (pid == 0) {
        setenv("XDG_RUNTIME_DIR", "/tmp", 1);
        setenv("WAYLAND_DISPLAY", "wayland-0", 1);
        setenv("GDK_BACKEND", "wayland", 1);
        setenv("XCURSOR_PATH", "/usr/share/icons", 1);
        setenv("XCURSOR_THEME", "default", 1);
        char *const cargv[] = { (char *)bin_path, NULL };
        execv(bin_path, cargv);
        _exit(127);
    }
    return pid;
}

int main(int argc, char **argv) {
    memset(&g_state, 0, sizeof(g_state));
    g_state.fb_fd = -1;

    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--test") == 0) g_state.test_mode = 1;
        else if (strcmp(argv[i], "--demo") == 0) g_state.demo_mode = 1;
    }

    signal(SIGTERM, handle_sig);
    signal(SIGINT, handle_sig);

    setenv("XDG_RUNTIME_DIR", "/tmp", 1);
    unlink("/tmp/wayland-0");

    fb_open();
    ksurf_open();
    g_state.pointer_x = (int)g_state.fb_w / 2;
    g_state.pointer_y = (int)g_state.fb_h / 2;

    if (g_state.demo_mode) {
        printf("[roket-compositor] Starting multi-window Wayland compositor (fb=%ux%u, mapped=%s)...\n",
               g_state.fb_w, g_state.fb_h, g_state.fb_ptr ? "yes" : "no");
        fflush(stdout);
        redraw_fb();
    }

    g_state.display = wl_display_create();
    if (!g_state.display) {
        fprintf(stderr, "roket-compositor: wl_display_create failed\n");
        fb_close();
        return 1;
    }
    g_state.loop = wl_display_get_event_loop(g_state.display);
    if (g_state.use_kms && g_state.drm_fd >= 0) {
        g_state.drm_ev_src = wl_event_loop_add_fd(
            g_state.loop, g_state.drm_fd, WL_EVENT_READABLE, on_drm_readable, NULL);
    }
    open_input_devices();

    if (wl_display_add_socket(g_state.display, "wayland-0") != 0) {
        fprintf(stderr, "roket-compositor: wl_display_add_socket failed\n");
        close_input_devices();
        wl_display_destroy(g_state.display);
        fb_close();
        return 2;
    }

    if (wl_display_init_shm(g_state.display) != 0) {
        fprintf(stderr, "roket-compositor: wl_display_init_shm failed\n");
        close_input_devices();
        wl_display_destroy(g_state.display);
        fb_close();
        return 3;
    }

    wl_global_create(g_state.display, &wl_compositor_interface, 4, NULL, bind_compositor);
    wl_global_create(g_state.display, &wl_data_device_manager_interface, 3, NULL, bind_data_device_manager);
    wl_global_create(g_state.display, &wl_output_interface, 2, NULL, bind_output);
    wl_global_create(g_state.display, &wl_seat_interface, 4, NULL, bind_seat);
    wl_global_create(g_state.display, &xdg_wm_base_interface, 1, NULL, bind_wm_base);
    wl_global_create(g_state.display, &zwlr_layer_shell_v1_interface, 4, NULL, bind_layer_shell);

    pid_t panel_pid = -1;
    pid_t demo_pid = -1;
    if (g_state.test_mode || g_state.demo_mode) {
        const char *panel_bin = getenv("ROKET_PANEL_BIN");
        if (!panel_bin || !panel_bin[0]) panel_bin = "/bin/roket-panel.elf";
        if (access(panel_bin, X_OK) == 0) {
            panel_pid = spawn_client(panel_bin);
        }

        const char *demo_bin = getenv("ROKET_GTK_DEMO_BIN");
        if (!demo_bin || !demo_bin[0]) demo_bin = "/bin/gtk_window_demo.elf";
        demo_pid = spawn_client(demo_bin);
        if (demo_pid < 0) {
            fprintf(stderr, "roket-compositor: fork failed\n");
            if (panel_pid > 0) {
                kill(panel_pid, SIGTERM);
                waitpid(panel_pid, NULL, 0);
            }
            close_input_devices();
            wl_display_destroy(g_state.display);
            fb_close();
            return 4;
        }
    }

    uint32_t start_ms = now_ms();
    int rc = 0;

    while (!g_sigterm && !g_state.done) {
        wl_display_flush_clients(g_state.display);
        int timeout_ms = g_state.test_mode ? 200 : 100;
        if (wl_event_loop_dispatch(g_state.loop, timeout_ms) < 0) {
            rc = 5;
            break;
        }
        if (g_state.done) {
            break;
        }
        if (g_state.test_mode && g_state.input_sent && g_state.layer_committed >= 1 &&
            (now_ms() - g_state.input_sent_ms) > 3000u) {
            g_state.done = 1;
            break;
        }
        if (g_state.test_mode && (now_ms() - start_ms) > 30000u) {
            fprintf(stderr, "roket-compositor: timeout (layer=%d, toplevel=%d)\n",
                    g_state.layer_committed, g_state.toplevel_frames);
            rc = 6;
            break;
        }
        if (panel_pid > 0) {
            int status = 0;
            if (waitpid(panel_pid, &status, WNOHANG) == panel_pid) {
                panel_pid = -1;
            }
        }
        if (demo_pid > 0) {
            int status = 0;
            if (waitpid(demo_pid, &status, WNOHANG) == demo_pid) {
                demo_pid = -1;
                if (g_state.test_mode && !g_state.done) {
                    fprintf(stderr, "roket-compositor: demo client exited early (status=%d)\n", status);
                    rc = 7;
                    break;
                }
            }
        }
        if (g_state.demo_mode && demo_pid < 0 && g_state.toplevel_frames > 0 && find_top_toplevel() == NULL) {
            break;
        }
    }

    g_state.done = 1;
    close_input_devices();
    wl_display_destroy(g_state.display);
    unlink("/tmp/wayland-0");
    ksurf_close();
    fb_close();

    stop_child(&demo_pid);
    stop_child(&panel_pid);

    if (g_state.test_mode) {
        if (rc == 0 && g_state.layer_committed >= 1 && g_state.toplevel_frames >= 1 &&
            g_state.toplevel_nonzero_px > 0 && g_state.input_sent) {
            printf("[TEST:gtk3-wayland-window] PASS (frames=%d, layer=%dx%d, toplevel=%dx%d, input=pointer+keyboard)\n",
                   g_state.toplevel_frames, g_state.layer_w, g_state.layer_h,
                   g_state.toplevel_w, g_state.toplevel_h);
            return 0;
        }
        return rc ? rc : 8;
    }

    return rc;
}
