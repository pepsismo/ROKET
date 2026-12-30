#include <stdio.h>
#include <string.h>
#include <gdk-pixbuf/gdk-pixbuf.h>
#include <atk/atk.h>
#include <xkbcommon/xkbcommon.h>
#include <epoxy/gl.h>
#include <epoxy/egl.h>

int main(void) {
    /* 1. gdk-pixbuf: create, fill, save PNG to buffer, reload via loader */
    GdkPixbuf *pb = gdk_pixbuf_new(GDK_COLORSPACE_RGB, TRUE, 8, 16, 16);
    if (!pb) {
        fprintf(stderr, "gtk_prereqs_test: gdk_pixbuf_new failed\n");
        return 1;
    }
    gdk_pixbuf_fill(pb, 0x112233FF);

    gchar *png_buf = NULL;
    gsize png_len = 0;
    GError *err = NULL;
    if (!gdk_pixbuf_save_to_buffer(pb, &png_buf, &png_len, "png", &err, NULL) ||
        png_len < 8 ||
        png_buf[0] != '\x89' || png_buf[1] != 'P' || png_buf[2] != 'N' || png_buf[3] != 'G') {
        fprintf(stderr, "gtk_prereqs_test: PNG save failed: %s\n", err ? err->message : "bad magic");
        if (err) g_error_free(err);
        g_free(png_buf);
        g_object_unref(pb);
        return 2;
    }
    g_object_unref(pb);

    GdkPixbufLoader *loader = gdk_pixbuf_loader_new_with_type("png", &err);
    if (!loader || !gdk_pixbuf_loader_write(loader, (const guchar *)png_buf, png_len, &err) ||
        !gdk_pixbuf_loader_close(loader, &err)) {
        fprintf(stderr, "gtk_prereqs_test: PNG loader failed: %s\n", err ? err->message : "unknown");
        if (err) g_error_free(err);
        if (loader) g_object_unref(loader);
        g_free(png_buf);
        return 3;
    }
    GdkPixbuf *reloaded = gdk_pixbuf_loader_get_pixbuf(loader);
    if (!reloaded || gdk_pixbuf_get_width(reloaded) != 16 || gdk_pixbuf_get_height(reloaded) != 16) {
        fprintf(stderr, "gtk_prereqs_test: reloaded pixbuf dimensions mismatch\n");
        g_object_unref(loader);
        g_free(png_buf);
        return 4;
    }
    g_object_unref(loader);
    g_free(png_buf);

    /* 2. atk: version check + AtkObject creation */
    const char *atk_ver = atk_get_version();
    if (!atk_ver || atk_ver[0] == '\0') {
        fprintf(stderr, "gtk_prereqs_test: atk_get_version failed\n");
        return 5;
    }
    AtkObject *atk_obj = g_object_new(ATK_TYPE_OBJECT, NULL);
    if (!atk_obj || !ATK_IS_OBJECT(atk_obj)) {
        fprintf(stderr, "gtk_prereqs_test: AtkObject creation failed\n");
        return 6;
    }
    atk_object_set_name(atk_obj, "roket-atk");
    const char *name = atk_object_get_name(atk_obj);
    if (!name || strcmp(name, "roket-atk") != 0) {
        fprintf(stderr, "gtk_prereqs_test: AtkObject name mismatch\n");
        g_object_unref(atk_obj);
        return 7;
    }
    g_object_unref(atk_obj);

    /* 3. libxkbcommon: context + keysym lookup */
    struct xkb_context *xkb_ctx = xkb_context_new(XKB_CONTEXT_NO_DEFAULT_INCLUDES);
    if (!xkb_ctx) {
        fprintf(stderr, "gtk_prereqs_test: xkb_context_new failed\n");
        return 8;
    }
    if (xkb_keysym_from_name("Return", XKB_KEYSYM_NO_FLAGS) != XKB_KEY_Return ||
        xkb_keysym_to_utf32(XKB_KEY_a) != (uint32_t)'a') {
        fprintf(stderr, "gtk_prereqs_test: xkb keysym check failed\n");
        xkb_context_unref(xkb_ctx);
        return 9;
    }
    xkb_context_unref(xkb_ctx);

    /* 4. libepoxy: symbol linkage & safe no-driver helper call */
    if (!epoxy_extension_in_string("EGL_KHR_platform_base EGL_EXT_platform_base", "EGL_KHR_platform_base")) {
        fprintf(stderr, "gtk_prereqs_test: epoxy_extension_in_string failed\n");
        return 10;
    }

    printf("[TEST:upstream-gtk-prereqs] PASS (gdk-pixbuf+atk+xkbcommon+epoxy+ld-musl)\n");
    return 0;
}
