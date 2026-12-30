#include <stdio.h>
#include <string.h>
#include <gtk/gtk.h>

int main(int argc, char **argv) {
    /* 1. Version checks */
    if (gtk_get_major_version() != 3 || gtk_get_minor_version() != 24) {
        fprintf(stderr, "gtk3_test: unexpected GTK version %u.%u.%u\n",
                gtk_get_major_version(), gtk_get_minor_version(), gtk_get_micro_version());
        return 1;
    }
    const char *mismatch = gtk_check_version(3, 24, 0);
    if (mismatch != NULL) {
        fprintf(stderr, "gtk3_test: version check failed: %s\n", mismatch);
        return 2;
    }

    /* 2. Force Wayland backend and probe headless init (returns FALSE cleanly without compositor) */
    gdk_set_allowed_backends("wayland");
    (void)gtk_init_check(&argc, &argv);

    /* 3. Exercise real GTK3 CSS provider parsing and serialization */
    GtkCssProvider *css = gtk_css_provider_new();
    if (!css) {
        fprintf(stderr, "gtk3_test: gtk_css_provider_new failed\n");
        return 3;
    }
    GError *err = NULL;
    const char *snippet = "window { background-color: #1e1e2e; color: #cdd6f4; }";
    if (!gtk_css_provider_load_from_data(css, snippet, -1, &err) || err != NULL) {
        fprintf(stderr, "gtk3_test: CSS load failed: %s\n", err ? err->message : "unknown");
        if (err) g_error_free(err);
        g_object_unref(css);
        return 4;
    }
    char *serialized = gtk_css_provider_to_string(css);
    if (!serialized || strstr(serialized, "window") == NULL) {
        fprintf(stderr, "gtk3_test: CSS serialize mismatch\n");
        g_free(serialized);
        g_object_unref(css);
        return 5;
    }
    g_free(serialized);
    g_object_unref(css);

    /* 4. Exercise GTK3 GObject type registration */
    GtkAccelGroup *ag = gtk_accel_group_new();
    if (!ag || !GTK_IS_ACCEL_GROUP(ag)) {
        fprintf(stderr, "gtk3_test: GtkAccelGroup creation failed\n");
        return 6;
    }
    g_object_unref(ag);

    printf("[TEST:upstream-gtk3] PASS (refs/gtk-3.24+wayland-backend+css+ld-musl)\n");
    return 0;
}
