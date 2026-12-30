#include <stdint.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef void    *HANDLE;
typedef void    *LPVOID;

__declspec(dllexport) void InitCommonControls(void) {}

__declspec(dllexport) BOOL InitCommonControlsEx(const void *picce) {
    (void)picce;
    return 1;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
