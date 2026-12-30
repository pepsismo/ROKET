#include <stdint.h>

typedef void *HANDLE;
typedef void *HKEY;
typedef uint32_t DWORD;
typedef int32_t LONG;

#define STD_OUTPUT_HANDLE  ((DWORD)-11)
#define HKEY_LOCAL_MACHINE ((HKEY)(uintptr_t)0x80000002u)
#define KEY_WRITE          0x20006u
#define REG_SZ             1u
#define REG_DWORD          4u

__declspec(dllimport) HANDLE GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, DWORD nBytes, DWORD *lpWritten, void *lpOverlapped);
__declspec(dllimport) LONG RegCreateKeyExA(HKEY hKey, const char *lpSubKey, DWORD Reserved, const char *lpClass, DWORD dwOptions, DWORD samDesired, void *lpSA, HKEY *phkResult, DWORD *lpdwDisp);
__declspec(dllimport) LONG RegSetValueExA(HKEY hKey, const char *lpValueName, DWORD Reserved, DWORD dwType, const uint8_t *lpData, DWORD cbData);
__declspec(dllimport) LONG RegCloseKey(HKEY hKey);
__declspec(dllimport) void ExitProcess(DWORD uExitCode);

static DWORD s_len(const char *s) {
    DWORD n = 0;
    while (s[n]) n++;
    return n;
}

static void write_str(HANDLE out, const char *s) {
    DWORD w = 0;
    WriteFile(out, s, s_len(s), &w, (void *)0);
}

static void set_sz(HKEY hk, const char *name, const char *val) {
    RegSetValueExA(hk, name, 0, REG_SZ, (const uint8_t *)val, s_len(val) + 1);
}

void _start(void) {
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    HKEY hk = (HKEY)0;
    DWORD disp = 0;
    LONG rc = RegCreateKeyExA(
        HKEY_LOCAL_MACHINE,
        "SYSTEM\\CurrentControlSet\\Services\\RoketWinSvc",
        0, (const char *)0, 0, KEY_WRITE, (void *)0, &hk, &disp
    );
    if (rc != 0) {
        write_str(out, "services: failed to open SCM registry key\n");
        ExitProcess(1);
    }

    DWORD start_auto = 2;
    set_sz(hk, "DisplayName", "Roket Windows Core Service");
    set_sz(hk, "ImagePath", "C:\\Windows\\System32\\sysinfo.exe");
    RegSetValueExA(hk, "Start", 0, REG_DWORD, (const uint8_t *)&start_auto, sizeof(start_auto));
    set_sz(hk, "State", "RUNNING");
    RegCloseKey(hk);

    write_str(out, "[SCM] RoketWinSvc initialized (RUNNING)\n");
    ExitProcess(0);
}
