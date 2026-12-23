#include <stdint.h>

/* Real Mach-O 64-bit dynamic library (/boot/libroket.dylib, MH_DYLIB) */
static uint64_t g_dylib_seed = 7000ULL;

uint64_t roket_dylib_compute(uint64_t a, uint64_t b) {
    return g_dylib_seed + a * 100ULL + b;
}
