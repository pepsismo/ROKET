#include <stdint.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef int32_t  HRESULT;
typedef void    *HANDLE;
typedef void    *HWND;
typedef void    *LPVOID;

__declspec(dllexport) HRESULT DwmIsCompositionEnabled(BOOL *pfEnabled) {
    if (pfEnabled) *pfEnabled = 1;
    return 0; /* S_OK */
}

__declspec(dllexport) HRESULT DwmSetWindowAttribute(HWND hwnd, DWORD attr, const void *pv, DWORD cb) {
    (void)hwnd; (void)attr; (void)pv; (void)cb;
    return 0;
}

__declspec(dllexport) HRESULT DwmGetWindowAttribute(HWND hwnd, DWORD attr, void *pv, DWORD cb) {
    (void)hwnd; (void)attr; (void)pv; (void)cb;
    return 0;
}

__declspec(dllexport) HRESULT DwmExtendFrameIntoClientArea(HWND hwnd, const void *margins) {
    (void)hwnd; (void)margins;
    return 0;
}

__declspec(dllexport) HRESULT DwmFlush(void) {
    return 0;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
