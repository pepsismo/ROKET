#include <stdint.h>
#include <stddef.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef int32_t  HRESULT;
typedef uint16_t WCHAR;
typedef void    *HANDLE;
typedef void    *LPVOID;

__declspec(dllimport) HANDLE GetProcessHeap(void);
__declspec(dllimport) LPVOID HeapAlloc(HANDLE hHeap, DWORD dwFlags, size_t dwBytes);
__declspec(dllimport) LPVOID HeapReAlloc(HANDLE hHeap, DWORD dwFlags, LPVOID lpMem, size_t dwBytes);
__declspec(dllimport) BOOL HeapFree(HANDLE hHeap, DWORD dwFlags, LPVOID lpMem);

__declspec(dllexport) HRESULT CoInitialize(LPVOID reserved) {
    (void)reserved;
    return 0; /* S_OK */
}

__declspec(dllexport) HRESULT CoInitializeEx(LPVOID reserved, DWORD coInit) {
    (void)reserved; (void)coInit;
    return 0; /* S_OK */
}

__declspec(dllexport) void CoUninitialize(void) {}

__declspec(dllexport) LPVOID CoTaskMemAlloc(size_t cb) {
    return HeapAlloc(GetProcessHeap(), 0, cb);
}

__declspec(dllexport) LPVOID CoTaskMemRealloc(LPVOID pv, size_t cb) {
    return HeapReAlloc(GetProcessHeap(), 0, pv, cb);
}

__declspec(dllexport) void CoTaskMemFree(LPVOID pv) {
    if (pv) HeapFree(GetProcessHeap(), 0, pv);
}

__declspec(dllexport) HRESULT CoCreateInstance(
    const void *rclsid,
    void *pUnkOuter,
    DWORD dwClsContext,
    const void *riid,
    LPVOID *ppv
) {
    (void)rclsid; (void)pUnkOuter; (void)dwClsContext; (void)riid;
    if (ppv) *ppv = NULL;
    return (HRESULT)0x80040154U; /* REGDB_E_CLASSNOTREG */
}

static void put_hex_w(WCHAR *dst, size_t *pos, uint32_t val, int digits) {
    static const char hex[] = "0123456789ABCDEF";
    for (int i = digits - 1; i >= 0; i--) {
        dst[(*pos)++] = (WCHAR)hex[(val >> (i * 4)) & 0xFU];
    }
}

__declspec(dllexport) int StringFromGUID2(const uint8_t *guid, WCHAR *lpsz, int cchMax) {
    if (!guid || !lpsz || cchMax < 39) return 0;
    uint32_t d1 = (uint32_t)guid[0] | ((uint32_t)guid[1] << 8) | ((uint32_t)guid[2] << 16) | ((uint32_t)guid[3] << 24);
    uint32_t d2 = (uint32_t)guid[4] | ((uint32_t)guid[5] << 8);
    uint32_t d3 = (uint32_t)guid[6] | ((uint32_t)guid[7] << 8);
    size_t pos = 0;
    lpsz[pos++] = '{';
    put_hex_w(lpsz, &pos, d1, 8);
    lpsz[pos++] = '-';
    put_hex_w(lpsz, &pos, d2, 4);
    lpsz[pos++] = '-';
    put_hex_w(lpsz, &pos, d3, 4);
    lpsz[pos++] = '-';
    put_hex_w(lpsz, &pos, guid[8], 2);
    put_hex_w(lpsz, &pos, guid[9], 2);
    lpsz[pos++] = '-';
    for (int i = 10; i < 16; i++) put_hex_w(lpsz, &pos, guid[i], 2);
    lpsz[pos++] = '}';
    lpsz[pos++] = 0;
    return (int)pos;
}

__declspec(dllexport) HRESULT GetErrorInfo(DWORD dwReserved, LPVOID *pperrinfo) {
    (void)dwReserved;
    if (pperrinfo) *pperrinfo = NULL;
    return 1; /* S_FALSE */
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
