#include <stdio.h>
#include <gtk/gtk.h>
#include <libxfce4ui/libxfce4ui.h>

int main(int argc, char **argv) {
    (void)argc;
    (void)argv;

    if (libxfce4ui_major_version != 4 || libxfce4ui_check_version(4, 20, 0) != NULL) {
        fprintf(stderr, "xfce4ui_test: unexpected libxfce4ui version %u.%u.%u\n",
                libxfce4ui_major_version, libxfce4ui_minor_version, libxfce4ui_micro_version);
        return 1;
    }

    gdk_set_allowed_backends("wayland");

    if (xfce_titled_dialog_get_type() == G_TYPE_INVALID) {
        fprintf(stderr, "xfce4ui_test: XfceTitledDialog GType invalid\n");
        return 2;
    }

    if (xfce_filename_input_get_type() == G_TYPE_INVALID) {
        fprintf(stderr, "xfce4ui_test: XfceFilenameInput GType invalid\n");
        return 3;
    }

    printf("[TEST:upstream-libxfce4ui] PASS (refs/libxfce4ui-2+gtk3-wayland+ld-musl)\n");
    return 0;
}
