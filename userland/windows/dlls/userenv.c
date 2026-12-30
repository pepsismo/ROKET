#include <stdint.h>
#include <stddef.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef uint16_t WCHAR;
typedef void    *HANDLE;
typedef void    *LPVOID;

__declspec(dllexport) BOOL GetUserProfileDirectoryW(HANDLE hToken, WCHAR *lpProfileDir, DWORD *lpcchSize) {
    (void)hToken;
    static const char *prof = "C:\\Users\\roket";
    DWORD needed = 15;
    if (!lpcchSize) return 0;
    if (!lpProfileDir || *lpcchSize < needed) {
        *lpcchSize = needed;
        return 0;
    }
    for (DWORD i = 0; i < needed; i++) {
        lpProfileDir[i] = (WCHAR)(unsigned char)prof[i];
    }
    *lpcchSize = needed;
    return 1;
}

__declspec(dllexport) BOOL CreateEnvironmentBlock(LPVOID *lpEnvironment, HANDLE hToken, BOOL bInherit) {
    (void)hToken; (void)bInherit;
    if (lpEnvironment) *lpEnvironment = NULL;
    return 0;
}

__declspec(dllexport) BOOL DestroyEnvironmentBlock(LPVOID lpEnvironment) {
    (void)lpEnvironment;
    return 1;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
