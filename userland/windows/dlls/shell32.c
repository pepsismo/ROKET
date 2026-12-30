#include <stdint.h>
#include <stddef.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef int32_t  HRESULT;
typedef uint16_t WCHAR;
typedef void    *HANDLE;
typedef void    *HINSTANCE;
typedef void    *HWND;
typedef void    *LPVOID;

__declspec(dllimport) HANDLE GetProcessHeap(void);
__declspec(dllimport) LPVOID HeapAlloc(HANDLE hHeap, DWORD dwFlags, size_t dwBytes);
__declspec(dllimport) BOOL CreateProcessA(const char *app, char *cmd, void *pa, void *ta, BOOL inh, DWORD fl, void *env, const char *cwd, void *si, void *pi);
__declspec(dllimport) BOOL CreateProcessW(const WCHAR *app, WCHAR *cmd, void *pa, void *ta, BOOL inh, DWORD fl, void *env, const WCHAR *cwd, void *si, void *pi);

static const char *folder_for_csidl_a(int csidl) {
    switch (csidl & 0xFF) {
        case 0x24: return "C:\\Windows";
        case 0x25: return "C:\\Windows\\System32";
        case 0x28: return "C:\\Users\\roket";
        case 0x00:
        case 0x10: return "C:\\Users\\roket\\Desktop";
        case 0x1A: return "C:\\Users\\roket\\AppData\\Roaming";
        case 0x1C: return "C:\\Users\\roket\\AppData\\Local";
        default:   return "C:\\Users\\roket";
    }
}

__declspec(dllexport) HRESULT SHGetFolderPathA(HWND hwnd, int csidl, HANDLE token, DWORD flags, char *out) {
    (void)hwnd; (void)token; (void)flags;
    if (!out) return (HRESULT)0x80070057U;
    const char *src = folder_for_csidl_a(csidl);
    size_t i = 0;
    while (src[i]) { out[i] = src[i]; i++; }
    out[i] = '\0';
    return 0;
}

__declspec(dllexport) HRESULT SHGetFolderPathW(HWND hwnd, int csidl, HANDLE token, DWORD flags, WCHAR *out) {
    (void)hwnd; (void)token; (void)flags;
    if (!out) return (HRESULT)0x80070057U;
    const char *src = folder_for_csidl_a(csidl);
    size_t i = 0;
    while (src[i]) { out[i] = (WCHAR)(unsigned char)src[i]; i++; }
    out[i] = 0;
    return 0;
}

__declspec(dllexport) HRESULT SHGetKnownFolderPath(const void *rfid, DWORD flags, HANDLE token, WCHAR **ppszPath) {
    (void)rfid; (void)flags; (void)token;
    if (!ppszPath) return (HRESULT)0x80070057U;
    const char *src = "C:\\Users\\roket";
    size_t n = 0;
    while (src[n]) n++;
    WCHAR *buf = (WCHAR *)HeapAlloc(GetProcessHeap(), 0, (n + 1) * sizeof(WCHAR));
    if (!buf) return (HRESULT)0x8007000EU;
    for (size_t i = 0; i <= n; i++) buf[i] = (WCHAR)(unsigned char)src[i];
    *ppszPath = buf;
    return 0;
}

__declspec(dllexport) WCHAR **CommandLineToArgvW(const WCHAR *cmd, int *pNumArgs) {
    if (!cmd || !pNumArgs) return NULL;
    size_t len = 0;
    while (cmd[len]) len++;
    size_t max_args = 32;
    size_t ptrs_bytes = max_args * sizeof(WCHAR *);
    size_t pool_bytes = (len + 1) * sizeof(WCHAR);
    uint8_t *mem = (uint8_t *)HeapAlloc(GetProcessHeap(), 0, ptrs_bytes + pool_bytes);
    if (!mem) return NULL;
    WCHAR **argv = (WCHAR **)mem;
    WCHAR *pool = (WCHAR *)(mem + ptrs_bytes);
    for (size_t i = 0; i <= len; i++) pool[i] = cmd[i];

    int argc = 0;
    WCHAR *p = pool;
    while (*p && argc < (int)max_args - 1) {
        while (*p == ' ' || *p == '\t') p++;
        if (!*p) break;
        if (*p == '"') {
            p++;
            argv[argc++] = p;
            while (*p && *p != '"') p++;
            if (*p) *p++ = 0;
        } else {
            argv[argc++] = p;
            while (*p && *p != ' ' && *p != '\t') p++;
            if (*p) *p++ = 0;
        }
    }
    argv[argc] = NULL;
    *pNumArgs = argc;
    return argv;
}

__declspec(dllexport) HINSTANCE ShellExecuteA(HWND hwnd, const char *op, const char *file, const char *params, const char *dir, int show) {
    (void)hwnd; (void)op; (void)params; (void)show;
    if (!file) return (HINSTANCE)2;
    uint8_t si[104];
    uint8_t pi[24];
    for (size_t i = 0; i < sizeof(si); i++) ((volatile uint8_t *)si)[i] = 0;
    for (size_t i = 0; i < sizeof(pi); i++) ((volatile uint8_t *)pi)[i] = 0;
    return CreateProcessA(file, NULL, NULL, NULL, 0, 0, NULL, dir, si, pi) ? (HINSTANCE)33 : (HINSTANCE)2;
}

__declspec(dllexport) HINSTANCE ShellExecuteW(HWND hwnd, const WCHAR *op, const WCHAR *file, const WCHAR *params, const WCHAR *dir, int show) {
    (void)hwnd; (void)op; (void)params; (void)show;
    if (!file) return (HINSTANCE)2;
    uint8_t si[104];
    uint8_t pi[24];
    for (size_t i = 0; i < sizeof(si); i++) ((volatile uint8_t *)si)[i] = 0;
    for (size_t i = 0; i < sizeof(pi); i++) ((volatile uint8_t *)pi)[i] = 0;
    return CreateProcessW(file, NULL, NULL, NULL, 0, 0, NULL, dir, si, pi) ? (HINSTANCE)33 : (HINSTANCE)2;
}

__declspec(dllexport) BOOL IsUserAnAdmin(void) {
    return 0;
}

__declspec(dllexport) BOOL ShellExecuteExW(void *pExecInfo) {
    (void)pExecInfo;
    return 0;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
