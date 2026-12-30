#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <cairo.h>
#include <pixman.h>
#include <wayland-client.h>

#define W 180
#define H 96
#define STRIDE (W * 4)
#define BYTES (STRIDE * H)

static struct wl_compositor *g_comp = NULL;
static struct wl_shm *g_shm = NULL;

static void reg_global(void *data, struct wl_registry *reg, uint32_t name,
                       const char *iface, uint32_t ver) {
    (void)data;
    if (strcmp(iface, "wl_compositor") == 0) {
        g_comp = wl_registry_bind(reg, name, &wl_compositor_interface, ver < 4 ? ver : 4);
    } else if (strcmp(iface, "wl_shm") == 0) {
        g_shm = wl_registry_bind(reg, name, &wl_shm_interface, 1);
    }
}

static void reg_remove(void *data, struct wl_registry *reg, uint32_t name) {
    (void)data; (void)reg; (void)name;
}

static const struct wl_registry_listener g_reg_listener = {
    .global = reg_global,
    .global_remove = reg_remove,
};

int main(void) {
    /* 1. Verify pixman + cairo real vector rendering into a zero-copy memfd buffer */
    int mfd = memfd_create("cairo-wl-shm", MFD_CLOEXEC);
    if (mfd < 0) return 1;
    if (ftruncate(mfd, BYTES) != 0) return 2;
    uint8_t *buf = (uint8_t *)mmap(NULL, BYTES, PROT_READ | PROT_WRITE, MAP_SHARED, mfd, 0);
    if (buf == MAP_FAILED) return 3;

    cairo_surface_t *cs = cairo_image_surface_create_for_data(buf, CAIRO_FORMAT_ARGB32, W, H, STRIDE);
    cairo_t *cr = cairo_create(cs);

    cairo_set_source_rgb(cr, 0.118, 0.161, 0.231); /* #1E293B */
    cairo_paint(cr);
    cairo_set_source_rgb(cr, 0.220, 0.741, 0.973); /* #38BDF8 */
    cairo_rectangle(cr, 0, 0, W, 16);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.961, 0.620, 0.043); /* #F59E0B */
    cairo_arc(cr, W / 2.0, H / 2.0 + 8.0, 24.0, 0.0, 6.2831853);
    cairo_fill(cr);
    cairo_set_line_width(cr, 2.0);
    cairo_set_source_rgb(cr, 0.886, 0.910, 0.941);
    cairo_rectangle(cr, 1, 1, W - 2, H - 2);
    cairo_stroke(cr);

    cairo_surface_flush(cs);
    cairo_destroy(cr);
    cairo_surface_destroy(cs);

    /* Sanity check rendered pixels */
    uint32_t *px = (uint32_t *)buf;
    if (px[8 * W + 10] == px[(H / 2 + 8) * W + (W / 2)]) return 4;

    /* 2. Launch /bin/roket-wayland.elf and connect via real libwayland-client.so.0 */
    pid_t pid = fork();
    if (pid < 0) return 5;
    if (pid == 0) {
        char *argv[] = { "/bin/roket-wayland.elf", NULL };
        char *envp[] = { "WAYLAND_DISPLAY=/tmp/wayland-0", NULL };
        execve("/bin/roket-wayland.elf", argv, envp);
        _exit(127);
    }

    struct wl_display *dpy = NULL;
    for (int i = 0; i < 30; i++) {
        dpy = wl_display_connect("/tmp/wayland-0");
        if (dpy) break;
        struct timespec ts = { 0, 5000000 };
        nanosleep(&ts, NULL);
    }
    if (!dpy) return 6;

    struct wl_registry *reg = wl_display_get_registry(dpy);
    wl_registry_add_listener(reg, &g_reg_listener, NULL);
    wl_display_roundtrip(dpy);
    if (!g_comp || !g_shm) return 7;

    struct wl_surface *surf = wl_compositor_create_surface(g_comp);
    struct wl_shm_pool *pool = wl_shm_create_pool(g_shm, mfd, BYTES);
    struct wl_buffer *wbuf = wl_shm_pool_create_buffer(pool, 0, W, H, STRIDE, WL_SHM_FORMAT_XRGB8888);
    wl_surface_attach(surf, wbuf, 0, 0);
    wl_surface_commit(surf);
    wl_display_roundtrip(dpy);

    wl_buffer_destroy(wbuf);
    wl_shm_pool_destroy(pool);
    wl_surface_destroy(surf);
    wl_shm_destroy(g_shm);
    wl_compositor_destroy(g_comp);
    wl_registry_destroy(reg);
    wl_display_disconnect(dpy);

    munmap(buf, BYTES);
    close(mfd);

    int status = -1;
    if (waitpid(pid, &status, 0) != pid || !WIFEXITED(status) || WEXITSTATUS(status) != 0) {
        return 8;
    }

    printf("[TEST:upstream-gfx-stack] PASS (wayland-1.23+pixman-0.44+cairo-1.18+ld-musl)\n");
    fflush(stdout);
    return 0;
}
