#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/input-event-codes.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#include <wayland-client.h>
#include "wlr-layer-shell-unstable-v1-client-protocol.h"

static volatile sig_atomic_t g_quit = 0;

static struct wl_compositor *g_comp = NULL;
static struct wl_shm *g_shm = NULL;
static struct wl_seat *g_seat = NULL;
static struct wl_pointer *g_pointer = NULL;
static struct zwlr_layer_shell_v1 *g_layer_shell = NULL;
static struct wl_surface *g_surface = NULL;
static struct zwlr_layer_surface_v1 *g_layer_surface = NULL;
static struct wl_buffer *g_buffer = NULL;
static int g_shm_fd = -1;
static uint32_t *g_shm_ptr = NULL;
static size_t g_shm_len = 0;
static int g_ptr_x = -1;
static int g_ptr_y = -1;

/* Minimal 5x7 uppercase bitmap font (row-major, bit 4 = left pixel) */
static const uint8_t *glyph_5x7(char c) {
    static const uint8_t A[7] = {0x0E,0x11,0x11,0x1F,0x11,0x11,0x11};
    static const uint8_t B[7] = {0x1E,0x11,0x11,0x1E,0x11,0x11,0x1E};
    static const uint8_t C[7] = {0x0E,0x11,0x10,0x10,0x10,0x11,0x0E};
    static const uint8_t D[7] = {0x1C,0x12,0x11,0x11,0x11,0x12,0x1C};
    static const uint8_t E[7] = {0x1F,0x10,0x10,0x1E,0x10,0x10,0x1F};
    static const uint8_t F[7] = {0x1F,0x10,0x10,0x1E,0x10,0x10,0x10};
    static const uint8_t H[7] = {0x11,0x11,0x11,0x1F,0x11,0x11,0x11};
    static const uint8_t K[7] = {0x11,0x12,0x14,0x18,0x14,0x12,0x11};
    static const uint8_t M[7] = {0x11,0x1B,0x15,0x15,0x11,0x11,0x11};
    static const uint8_t N[7] = {0x11,0x19,0x15,0x13,0x11,0x11,0x11};
    static const uint8_t O[7] = {0x0E,0x11,0x11,0x11,0x11,0x11,0x0E};
    static const uint8_t R[7] = {0x1E,0x11,0x11,0x1E,0x14,0x12,0x11};
    static const uint8_t T[7] = {0x1F,0x04,0x04,0x04,0x04,0x04,0x04};
    static const uint8_t U[7] = {0x11,0x11,0x11,0x11,0x11,0x11,0x0E};
    static const uint8_t X[7] = {0x11,0x11,0x0A,0x04,0x0A,0x11,0x11};
    switch (c) {
        case 'A': return A; case 'B': return B; case 'C': return C; case 'D': return D;
        case 'E': return E; case 'F': return F; case 'H': return H; case 'K': return K;
        case 'M': return M; case 'N': return N; case 'O': return O; case 'R': return R;
        case 'T': return T; case 'U': return U; case 'X': return X;
        default: return NULL;
    }
}

static void fill_rect(uint32_t *px, uint32_t bw, uint32_t bh,
                      uint32_t x, uint32_t y, uint32_t w, uint32_t h, uint32_t color) {
    for (uint32_t dy = 0; dy < h && y + dy < bh; dy++) {
        for (uint32_t dx = 0; dx < w && x + dx < bw; dx++) {
            px[(y + dy) * bw + (x + dx)] = color;
        }
    }
}

static void draw_text(uint32_t *px, uint32_t bw, uint32_t bh,
                      uint32_t x, uint32_t y, const char *s, uint32_t color) {
    for (size_t i = 0; s[i]; i++) {
        const uint8_t *g = glyph_5x7(s[i]);
        if (g) {
            for (uint32_t r = 0; r < 7 && y + r < bh; r++) {
                for (uint32_t c = 0; c < 5 && x + c < bw; c++) {
                    if (g[r] & (1u << (4u - c))) {
                        px[(y + r) * bw + (x + c)] = color;
                    }
                }
            }
        }
        x += 6;
    }
}

static void draw_button(uint32_t *px, uint32_t bw, uint32_t bh,
                        uint32_t x, uint32_t w, uint32_t accent, const char *label) {
    uint32_t h = bh > 8 ? bh - 8 : bh;
    fill_rect(px, bw, bh, x, 4, w, h, 0xFF334155u);
    fill_rect(px, bw, bh, x, 4, 3, h, accent);
    draw_text(px, bw, bh, x + 8, 8, label, 0xFFE2E8F0u);
}

static void draw_panel(uint32_t *px, uint32_t w, uint32_t h) {
    fill_rect(px, w, h, 0, 0, w, h, 0xFF1E293Bu);
    if (h > 0) {
        fill_rect(px, w, h, 0, h - 1, w, 1, 0xFF38BDF8u);
    }
    /* Clickable launcher buttons */
    draw_button(px, w, h, 6, 66, 0xFF38BDF8u, "THUNAR");
    draw_button(px, w, h, 78, 58, 0xFF34D399u, "ABOUT");
    draw_button(px, w, h, 142, 52, 0xFFFBBF24u, "DEMO");
    draw_button(px, w, h, 200, 56, 0xFFA78BFAu, "WIN32");

    /* Status pill on right */
    if (w > 290) {
        uint32_t sx = w - 88;
        uint32_t sh = h > 8 ? h - 8 : h;
        fill_rect(px, w, h, sx, 4, 82, sh, 0xFF0F172Au);
        draw_text(px, w, h, sx + 10, 8, "ROKET XFCE", 0xFF38BDF8u);
    }
}

static void launch_app(const char *path, char *const argv[]) {
    pid_t pid = fork();
    if (pid == 0) {
        execv(path, argv);
        _exit(127);
    }
}

static void pointer_enter(void *data, struct wl_pointer *p, uint32_t serial,
                          struct wl_surface *surf, wl_fixed_t sx, wl_fixed_t sy) {
    (void)data; (void)p; (void)serial; (void)surf;
    g_ptr_x = wl_fixed_to_int(sx);
    g_ptr_y = wl_fixed_to_int(sy);
}

static void pointer_leave(void *data, struct wl_pointer *p, uint32_t serial,
                          struct wl_surface *surf) {
    (void)data; (void)p; (void)serial; (void)surf;
    g_ptr_x = -1;
    g_ptr_y = -1;
}

static void pointer_motion(void *data, struct wl_pointer *p, uint32_t time,
                           wl_fixed_t sx, wl_fixed_t sy) {
    (void)data; (void)p; (void)time;
    g_ptr_x = wl_fixed_to_int(sx);
    g_ptr_y = wl_fixed_to_int(sy);
}

static void pointer_button(void *data, struct wl_pointer *p, uint32_t serial,
                           uint32_t time, uint32_t button, uint32_t state) {
    (void)data; (void)p; (void)serial; (void)time;
    if (button != BTN_LEFT || state != WL_POINTER_BUTTON_STATE_PRESSED) return;
    if (g_ptr_x >= 6 && g_ptr_x < 72) {
        char *const args[] = { "/bin/thunar.elf", "/home/roket", NULL };
        launch_app("/bin/thunar.elf", args);
    } else if (g_ptr_x >= 78 && g_ptr_x < 136) {
        char *const args[] = { "/bin/xfce4-about.elf", NULL };
        launch_app("/bin/xfce4-about.elf", args);
    } else if (g_ptr_x >= 142 && g_ptr_x < 194) {
        char *const args[] = { "/bin/gtk_window_demo.elf", NULL };
        launch_app("/bin/gtk_window_demo.elf", args);
    } else if (g_ptr_x >= 200 && g_ptr_x < 256) {
        char *const args[] = { "/c/Windows/System32/win_gfx.exe", NULL };
        launch_app("/c/Windows/System32/win_gfx.exe", args);
    }
}

static void pointer_axis(void *data, struct wl_pointer *p, uint32_t time,
                         uint32_t axis, wl_fixed_t value) {
    (void)data; (void)p; (void)time; (void)axis; (void)value;
}

static void pointer_frame(void *data, struct wl_pointer *p) {
    (void)data; (void)p;
}

static const struct wl_pointer_listener g_pointer_listener = {
    .enter = pointer_enter,
    .leave = pointer_leave,
    .motion = pointer_motion,
    .button = pointer_button,
    .axis = pointer_axis,
    .frame = pointer_frame,
};

static void seat_capabilities(void *data, struct wl_seat *seat, uint32_t caps) {
    (void)data;
    if ((caps & WL_SEAT_CAPABILITY_POINTER) && !g_pointer) {
        g_pointer = wl_seat_get_pointer(seat);
        wl_pointer_add_listener(g_pointer, &g_pointer_listener, NULL);
    }
}

static void seat_name(void *data, struct wl_seat *seat, const char *name) {
    (void)data; (void)seat; (void)name;
}

static const struct wl_seat_listener g_seat_listener = {
    .capabilities = seat_capabilities,
    .name = seat_name,
};

static void layer_surface_configure(void *data, struct zwlr_layer_surface_v1 *ls,
                                    uint32_t serial, uint32_t width, uint32_t height) {
    (void)data;
    zwlr_layer_surface_v1_ack_configure(ls, serial);

    if (width == 0) width = 640;
    if (height == 0) height = 24;

    if (g_buffer) {
        wl_buffer_destroy(g_buffer);
        g_buffer = NULL;
    }
    if (g_shm_ptr) {
        munmap(g_shm_ptr, g_shm_len);
        g_shm_ptr = NULL;
        g_shm_len = 0;
    }
    if (g_shm_fd >= 0) {
        close(g_shm_fd);
        g_shm_fd = -1;
    }

    size_t stride = (size_t)width * 4u;
    size_t size = stride * (size_t)height;
    int fd = memfd_create("roket-panel-shm", MFD_CLOEXEC);
    if (fd < 0) return;
    if (ftruncate(fd, (off_t)size) != 0) {
        close(fd);
        return;
    }
    void *p = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (p == MAP_FAILED) {
        close(fd);
        return;
    }
    draw_panel((uint32_t *)p, width, height);

    struct wl_shm_pool *pool = wl_shm_create_pool(g_shm, fd, (int32_t)size);
    g_buffer = wl_shm_pool_create_buffer(pool, 0, (int32_t)width, (int32_t)height,
                                         (int32_t)stride, WL_SHM_FORMAT_ARGB8888);
    wl_shm_pool_destroy(pool);

    g_shm_fd = fd;
    g_shm_ptr = (uint32_t *)p;
    g_shm_len = size;

    wl_surface_attach(g_surface, g_buffer, 0, 0);
    wl_surface_damage(g_surface, 0, 0, (int32_t)width, (int32_t)height);
    wl_surface_commit(g_surface);
}

static void layer_surface_closed(void *data, struct zwlr_layer_surface_v1 *ls) {
    (void)data;
    (void)ls;
    g_quit = 1;
}

static const struct zwlr_layer_surface_v1_listener g_layer_listener = {
    .configure = layer_surface_configure,
    .closed = layer_surface_closed,
};

static void registry_global(void *data, struct wl_registry *reg,
                            uint32_t name, const char *iface, uint32_t ver) {
    (void)data;
    if (strcmp(iface, wl_compositor_interface.name) == 0) {
        uint32_t v = ver < 4 ? ver : 4;
        g_comp = wl_registry_bind(reg, name, &wl_compositor_interface, v);
    } else if (strcmp(iface, wl_shm_interface.name) == 0) {
        g_shm = wl_registry_bind(reg, name, &wl_shm_interface, 1);
    } else if (strcmp(iface, wl_seat_interface.name) == 0) {
        uint32_t v = ver < 4 ? ver : 4;
        g_seat = wl_registry_bind(reg, name, &wl_seat_interface, v);
        wl_seat_add_listener(g_seat, &g_seat_listener, NULL);
    } else if (strcmp(iface, zwlr_layer_shell_v1_interface.name) == 0) {
        uint32_t v = ver < 4 ? ver : 4;
        g_layer_shell = wl_registry_bind(reg, name, &zwlr_layer_shell_v1_interface, v);
    }
}

static void registry_global_remove(void *data, struct wl_registry *reg, uint32_t name) {
    (void)data; (void)reg; (void)name;
}

static const struct wl_registry_listener g_registry_listener = {
    .global = registry_global,
    .global_remove = registry_global_remove,
};

int main(void) {
    signal(SIGCHLD, SIG_IGN);

    struct wl_display *dpy = wl_display_connect(NULL);
    if (!dpy) {
        fprintf(stderr, "roket-panel: wl_display_connect failed\n");
        return 1;
    }

    struct wl_registry *reg = wl_display_get_registry(dpy);
    wl_registry_add_listener(reg, &g_registry_listener, NULL);
    wl_display_roundtrip(dpy);

    if (!g_comp || !g_shm || !g_layer_shell) {
        fprintf(stderr, "roket-panel: missing required Wayland globals\n");
        wl_registry_destroy(reg);
        wl_display_disconnect(dpy);
        return 2;
    }

    g_surface = wl_compositor_create_surface(g_comp);
    g_layer_surface = zwlr_layer_shell_v1_get_layer_surface(
        g_layer_shell, g_surface, NULL,
        ZWLR_LAYER_SHELL_V1_LAYER_TOP, "roket-panel");
    zwlr_layer_surface_v1_add_listener(g_layer_surface, &g_layer_listener, NULL);
    zwlr_layer_surface_v1_set_anchor(
        g_layer_surface,
        ZWLR_LAYER_SURFACE_V1_ANCHOR_TOP |
        ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT |
        ZWLR_LAYER_SURFACE_V1_ANCHOR_RIGHT);
    zwlr_layer_surface_v1_set_size(g_layer_surface, 0, 24);
    zwlr_layer_surface_v1_set_exclusive_zone(g_layer_surface, 24);
    wl_surface_commit(g_surface);

    while (!g_quit && wl_display_dispatch(dpy) >= 0) {
    }

    if (g_buffer) wl_buffer_destroy(g_buffer);
    if (g_shm_ptr) munmap(g_shm_ptr, g_shm_len);
    if (g_shm_fd >= 0) close(g_shm_fd);
    if (g_pointer) wl_pointer_destroy(g_pointer);
    if (g_seat) wl_seat_destroy(g_seat);
    if (g_layer_surface) zwlr_layer_surface_v1_destroy(g_layer_surface);
    if (g_surface) wl_surface_destroy(g_surface);
    zwlr_layer_shell_v1_destroy(g_layer_shell);
    wl_shm_destroy(g_shm);
    wl_compositor_destroy(g_comp);
    wl_registry_destroy(reg);
    wl_display_disconnect(dpy);
    return 0;
}
