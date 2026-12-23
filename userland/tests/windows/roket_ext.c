#include <stdint.h>

typedef uint32_t DWORD;

/* Real PE32+ DLL importing kernel32.dll and exporting functions to user .exe apps! */
__declspec(dllimport) DWORD GetCurrentProcessId(void);

__declspec(dllexport) uint64_t roket_dll_mix(uint64_t a, uint64_t b) {
    DWORD pid = GetCurrentProcessId();
    return (pid > 0) ? (a * 100ULL + b + 7ULL) : 0ULL;
}

int DllMain(void *hinst, DWORD reason, void *reserved) {
    (void)hinst;
    (void)reason;
    (void)reserved;
    return 1;
}
