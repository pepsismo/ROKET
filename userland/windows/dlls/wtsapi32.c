#include <stdint.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef void    *HANDLE;
typedef void    *LPVOID;

__declspec(dllexport) BOOL WTSQueryUserToken(DWORD SessionId, HANDLE *phToken) {
    (void)SessionId;
    if (phToken) *phToken = NULL;
    return 0;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
