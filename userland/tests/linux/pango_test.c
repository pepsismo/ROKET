#include <stdio.h>
#include <string.h>
#include <fontconfig/fontconfig.h>
#include <cairo.h>
#include <pango/pangocairo.h>

int main(void) {
    if (!FcInit()) {
        fprintf(stderr, "pango_test: FcInit failed\n");
        return 1;
    }
    int fc_ver = FcGetVersion();
    if (fc_ver <= 20000) {
        fprintf(stderr, "pango_test: unexpected fontconfig version %d\n", fc_ver);
        return 2;
    }

    const char *pango_ver_str = pango_version_string();
    int pango_ver = pango_version();
    if (!pango_ver_str || pango_ver < 15000) {
        fprintf(stderr, "pango_test: unexpected pango version %d\n", pango_ver);
        return 3;
    }

    cairo_surface_t *surf = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, 128, 48);
    if (cairo_surface_status(surf) != CAIRO_STATUS_SUCCESS) {
        fprintf(stderr, "pango_test: cairo surface creation failed\n");
        return 4;
    }
    cairo_t *cr = cairo_create(surf);
    if (cairo_status(cr) != CAIRO_STATUS_SUCCESS) {
        fprintf(stderr, "pango_test: cairo_create failed\n");
        cairo_surface_destroy(surf);
        return 5;
    }

    PangoLayout *layout = pango_cairo_create_layout(cr);
    if (!layout) {
        fprintf(stderr, "pango_test: pango_cairo_create_layout failed\n");
        cairo_destroy(cr);
        cairo_surface_destroy(surf);
        return 6;
    }

    const char *msg = "Roket XFCE";
    pango_layout_set_text(layout, msg, -1);
    const char *got = pango_layout_get_text(layout);
    if (!got || strcmp(got, msg) != 0) {
        fprintf(stderr, "pango_test: layout text mismatch\n");
        g_object_unref(layout);
        cairo_destroy(cr);
        cairo_surface_destroy(surf);
        return 7;
    }

    int lines = pango_layout_get_line_count(layout);
    if (lines < 1) {
        fprintf(stderr, "pango_test: line count %d < 1\n", lines);
        g_object_unref(layout);
        cairo_destroy(cr);
        cairo_surface_destroy(surf);
        return 8;
    }

    int w = -1, h = -1;
    pango_layout_get_pixel_size(layout, &w, &h);
    if (w < 0 || h < 0) {
        fprintf(stderr, "pango_test: invalid pixel size %dx%d\n", w, h);
        g_object_unref(layout);
        cairo_destroy(cr);
        cairo_surface_destroy(surf);
        return 9;
    }

    g_object_unref(layout);
    cairo_destroy(cr);
    cairo_surface_destroy(surf);
    FcFini();

    printf("[TEST:upstream-pango] PASS (fontconfig+pango-1.56+pangocairo+ld-musl)\n");
    return 0;
}
