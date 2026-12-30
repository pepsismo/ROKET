#define _GNU_SOURCE
#include <fcntl.h>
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
static struct zwlr_layer_shell_v1 *g_layer_shell = NULL;
static struct wl_surface *g_surface = NULL;
static struct zwlr_layer_surface_v1 *g_layer_surface = NULL;
static struct wl_buffer *g_buffer = NULL;
static int g_shm_fd = -1;
static uint32_t *g_shm_ptr = NULL;
static size_t g_shm_len = 0;

static void fill_rect(uint32_t *px, uint32_t bw, uint32_t bh,
                      uint32_t x, uint32_t y, uint32_t w, uint32_t h, uint32_t color) {
    for (uint32_t dy = 0; dy < h && y + dy < bh; dy++) {
        for (uint32_t dx = 0; dx < w && x + dx < bw; dx++) {
            px[(y + dy) * bw + (x + dx)] = color;
        }
    }
}

static void draw_panel(uint32_t *px, uint32_t w, uint32_t h) {
    /* XFCE-style top panel (ARGB8888, opaque) */
    fill_rect(px, w, h, 0, 0, w, h, 0xFF232A34u);
    if (h > 0) {
        fill_rect(px, w, h, 0, h - 1, w, 1, 0xFF38BDF8u);
    }
    /* Applications pill on left */
    fill_rect(px, w, h, 6, 4, 86, h > 8 ? h - 8 : h, 0xFF334155u);
    fill_rect(px, w, h, 10, 8, 8, 8, 0xFF38BDF8u);
    fill_rect(px, w, h, 24, 10, 56, 4, 0xFFCBD5E1u);
    /* Status / clock pill on right */
    if (w > 96) {
        fill_rect(px, w, h, w - 74, 4, 68, h > 8 ? h - 8 : h, 0xFF334155u);
        fill_rect(px, w, h, w - 64, 10, 48, 4, 0xFF38BDF8u);
    }
}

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
    } else if (strcmp(iface, zwlr_layer_shell_v1_interface.name) == 0) {
        uint32_t v = ver < 4 ? ver : 4;
        g_layer_shell = wl_registry_bind(reg, name, &zwlr_layer_shell_v1_interface, v);
    }
}

static void registry_global_remove(void *data, struct wl_registry *reg, uint32_t name) {
    (void)data;
    (void)reg;
    (void)name;
}

static const struct wl_registry_listener g_registry_listener = {
    .global = registry_global,
    .global_remove = registry_global_remove,
};

int main(void) {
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
    if (g_layer_surface) zwlr_layer_surface_v1_destroy(g_layer_surface);
    if (g_surface) wl_surface_destroy(g_surface);
    zwlr_layer_shell_v1_destroy(g_layer_shell);
    wl_shm_destroy(g_shm);
    wl_compositor_destroy(g_comp);
    wl_registry_destroy(reg);
    wl_display_disconnect(dpy);
    return 0;
}
