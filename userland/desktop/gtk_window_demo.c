#include <gtk/gtk.h>

static const char *ROKET_CSS =
    "window {"
    "  background-color: #1e1e2e;"
    "  color: #cdd6f4;"
    "}"
    "headerbar {"
    "  background-color: #181825;"
    "  color: #cdd6f4;"
    "  border-bottom: 2px solid #38bdf8;"
    "  min-height: 36px;"
    "}"
    ".roket-title {"
    "  color: #38bdf8;"
    "  font-weight: bold;"
    "  font-size: 14px;"
    "}"
    ".roket-sub {"
    "  color: #a6adc8;"
    "  font-size: 11px;"
    "}"
    "button.roket-btn {"
    "  background-color: #0284c7;"
    "  color: #f8fafc;"
    "  border-radius: 6px;"
    "  padding: 6px 14px;"
    "  font-weight: bold;"
    "  border: none;"
    "}"
    "button.roket-btn:hover {"
    "  background-color: #38bdf8;"
    "  color: #0f172a;"
    "}"
    "entry.roket-entry {"
    "  background-color: #11111b;"
    "  color: #cdd6f4;"
    "  border: 1px solid #45475a;"
    "  border-radius: 4px;"
    "  padding: 4px 8px;"
    "}";

static void on_button_clicked(GtkButton *btn, gpointer user_data) {
    (void)user_data;
    gtk_button_set_label(btn, "Wayland Active!");
}

int main(int argc, char **argv) {
    gdk_set_allowed_backends("wayland");
    gtk_init(&argc, &argv);

    GtkCssProvider *provider = gtk_css_provider_new();
    gtk_css_provider_load_from_data(provider, ROKET_CSS, -1, NULL);
    GdkScreen *screen = gdk_screen_get_default();
    if (screen) {
        gtk_style_context_add_provider_for_screen(
            screen,
            GTK_STYLE_PROVIDER(provider),
            GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    g_object_unref(provider);

    GtkWidget *win = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(win), "Roket OS - GTK 3.24");
    gtk_window_set_default_size(GTK_WINDOW(win), 360, 200);
    g_signal_connect(win, "destroy", G_CALLBACK(gtk_main_quit), NULL);

    GtkWidget *header = gtk_header_bar_new();
    gtk_header_bar_set_show_close_button(GTK_HEADER_BAR(header), TRUE);
    gtk_header_bar_set_title(GTK_HEADER_BAR(header), "Roket OS - GTK 3.24");
    gtk_header_bar_set_subtitle(GTK_HEADER_BAR(header), "Wayland + Cairo + Pango + FreeType");
    gtk_window_set_titlebar(GTK_WINDOW(win), header);

    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 10);
    gtk_widget_set_margin_start(box, 16);
    gtk_widget_set_margin_end(box, 16);
    gtk_widget_set_margin_top(box, 16);
    gtk_widget_set_margin_bottom(box, 16);

    GtkWidget *title = gtk_label_new("GTK 3.24 running natively on roket!");
    gtk_style_context_add_class(gtk_widget_get_style_context(title), "roket-title");
    gtk_box_pack_start(GTK_BOX(box), title, FALSE, FALSE, 0);

    GtkWidget *sub = gtk_label_new("VirtIO-GPU /dev/fb0 + libwayland-server + musl");
    gtk_style_context_add_class(gtk_widget_get_style_context(sub), "roket-sub");
    gtk_box_pack_start(GTK_BOX(box), sub, FALSE, FALSE, 0);

    GtkWidget *entry = gtk_entry_new();
    gtk_entry_set_placeholder_text(GTK_ENTRY(entry), "Type here...");
    gtk_style_context_add_class(gtk_widget_get_style_context(entry), "roket-entry");
    gtk_box_pack_start(GTK_BOX(box), entry, FALSE, FALSE, 2);

    GtkWidget *btn = gtk_button_new_with_label("GTK3 Wayland OK");
    gtk_style_context_add_class(gtk_widget_get_style_context(btn), "roket-btn");
    gtk_widget_set_halign(btn, GTK_ALIGN_CENTER);
    g_signal_connect(btn, "clicked", G_CALLBACK(on_button_clicked), NULL);
    gtk_box_pack_start(GTK_BOX(box), btn, FALSE, FALSE, 6);

    gtk_container_add(GTK_CONTAINER(win), box);
    gtk_widget_show_all(win);
    gtk_widget_grab_focus(entry);

    gtk_main();
    return 0;
}
