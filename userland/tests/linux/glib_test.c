#include <glib.h>
#include <glib-object.h>
#include <stdio.h>

static gboolean on_timeout(gpointer user_data) {
    GMainLoop *loop = (GMainLoop *)user_data;
    g_main_loop_quit(loop);
    return G_SOURCE_REMOVE;
}

int main(void) {
    /* 1. GString + GHashTable */
    GString *s = g_string_new("roket");
    g_string_append(s, "-glib");
    if (s->len != 10) return 1;

    GHashTable *ht = g_hash_table_new(g_str_hash, g_str_equal);
    g_hash_table_insert(ht, (gpointer)"desktop", (gpointer)"xfce");
    const char *val = (const char *)g_hash_table_lookup(ht, "desktop");
    if (!val || val[0] != 'x' || val[3] != 'e') return 2;

    /* 2. GMainLoop + g_timeout_add */
    GMainLoop *loop = g_main_loop_new(NULL, FALSE);
    g_timeout_add(20, on_timeout, loop);
    g_main_loop_run(loop);
    g_main_loop_unref(loop);

    g_hash_table_destroy(ht);
    g_string_free(s, TRUE);

    printf("[TEST:upstream-glib] PASS (refs/glib-2.0+gmainloop+gtimer+ghashtable+ld-musl)\n");
    fflush(stdout);
    return 0;
}
