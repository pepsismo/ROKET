#include <stdint.h>

/* Real ELF64 shared library (/boot/libroket.so) dynamically loaded by ld-roket.so! */
static uint64_t g_so_bias = 1000ULL;

uint64_t roket_so_compute(uint64_t x, uint64_t y) {
    return g_so_bias + x * 10ULL + y;
}
