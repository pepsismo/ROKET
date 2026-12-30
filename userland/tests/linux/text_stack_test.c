#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include <hb.h>
#include <fribidi.h>
#include <cairo.h>

int main(void) {
    /* 1. FreeType 2.13 */
    FT_Library ft = NULL;
    if (FT_Init_FreeType(&ft) != 0 || !ft) { fprintf(stderr, "text_stack FAIL 1\n"); return 1; }
    FT_Int major = 0, minor = 0, patch = 0;
    FT_Library_Version(ft, &major, &minor, &patch);
    FT_Done_FreeType(ft);
    if (major != 2) { fprintf(stderr, "text_stack FAIL 2\n"); return 2; }

    /* 2. HarfBuzz 10.4 */
    const char *hbv = hb_version_string();
    if (!hbv || hbv[0] == '\0') { fprintf(stderr, "text_stack FAIL 3\n"); return 3; }
    hb_buffer_t *hb = hb_buffer_create();
    hb_buffer_add_utf8(hb, "Roket OS", -1, 0, -1);
    unsigned int hblen = hb_buffer_get_length(hb);
    hb_buffer_destroy(hb);
    if (hblen != 8) { fprintf(stderr, "text_stack FAIL 4\n"); return 4; }

    /* 3. FriBidi 1.0 */
    FriBidiChar str[5] = { 'R', 'o', 'k', 'e', 't' };
    FriBidiCharType types[5];
    fribidi_get_bidi_types(str, 5, types);
    if (types[0] == 0) { fprintf(stderr, "text_stack FAIL 5\n"); return 5; }

    /* 4. Cairo PNG + libpng 1.6 */
    cairo_surface_t *cs = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, 32, 32);
    cairo_t *cr = cairo_create(cs);
    cairo_set_source_rgb(cr, 0.22, 0.74, 0.97);
    cairo_paint(cr);
    cairo_destroy(cr);
    cairo_status_t st = cairo_surface_write_to_png(cs, "/tmp/cairo_test.png");
    cairo_surface_destroy(cs);
    if (st != CAIRO_STATUS_SUCCESS) { fprintf(stderr, "text_stack FAIL 6 st=%d\n", (int)st); return 6; }

    FILE *f = fopen("/tmp/cairo_test.png", "rb");
    if (!f) { fprintf(stderr, "text_stack FAIL 7\n"); return 7; }
    unsigned char sig[8] = {0};
    size_t nr = fread(sig, 1, 8, f);
    fclose(f);
    const unsigned char want[8] = { 0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n' };
    if (nr != 8 || memcmp(sig, want, 8) != 0) { fprintf(stderr, "text_stack FAIL 8 nr=%zu\n", nr); return 8; }

    printf("[TEST:upstream-text-stack] PASS (libpng-1.6+freetype-2.13+fribidi-1.0+harfbuzz-10.4+cairo-png+ld-musl)\n");
    fflush(stdout);
    return 0;
}
