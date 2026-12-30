#include <stdint.h>
#include <stddef.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef void    *HANDLE;
typedef void    *LPVOID;

static uint64_t g_rng_state = 0x9E3779B97F4A7C15ULL;

__declspec(dllexport) BOOL ProcessPrng(uint8_t *pbData, size_t cbData) {
    if (!pbData) return 0;
    for (size_t i = 0; i < cbData; i++) {
        uint64_t x = g_rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        g_rng_state = x;
        pbData[i] = (uint8_t)(x & 0xFFU);
    }
    return 1;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
