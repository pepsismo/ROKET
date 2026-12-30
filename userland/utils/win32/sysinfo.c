#include <stdint.h>

typedef void *HANDLE;
typedef void *HKEY;
typedef uint32_t DWORD;
typedef int32_t LONG;
typedef uint16_t WCHAR;

#define STD_OUTPUT_HANDLE ((DWORD)-11)
#define HKEY_LOCAL_MACHINE ((HKEY)(uintptr_t)0x80000002u)
#define KEY_READ 0x20019u
#define REG_SZ 1u

typedef struct {
    int16_t X;
    int16_t Y;
} COORD;

typedef struct {
    int16_t Left;
    int16_t Top;
    int16_t Right;
    int16_t Bottom;
} SMALL_RECT;

typedef struct {
    COORD dwSize;
    COORD dwCursorPosition;
    uint16_t wAttributes;
    SMALL_RECT srWindow;
    COORD dwMaximumWindowSize;
} CONSOLE_SCREEN_BUFFER_INFO;

__declspec(dllimport) HANDLE GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, DWORD nBytes, DWORD *lpWritten, void *lpOverlapped);
__declspec(dllimport) DWORD GetCurrentProcessId(void);
__declspec(dllimport) uint64_t GetTickCount64(void);
__declspec(dllimport) DWORD GetCurrentDirectoryW(DWORD nBufferLength, WCHAR *lpBuffer);
__declspec(dllimport) DWORD GetEnvironmentVariableW(const WCHAR *lpName, WCHAR *lpBuffer, DWORD nSize);
__declspec(dllimport) DWORD GetModuleFileNameW(HANDLE hModule, WCHAR *lpFilename, DWORD nSize);
__declspec(dllimport) int GetConsoleScreenBufferInfo(HANDLE hConsoleOutput, CONSOLE_SCREEN_BUFFER_INFO *lpInfo);
__declspec(dllimport) LONG RegOpenKeyExW(HKEY hKey, const WCHAR *lpSubKey, DWORD ulOptions, DWORD samDesired, HKEY *phkResult);
__declspec(dllimport) LONG RegQueryValueExW(HKEY hKey, const WCHAR *lpValueName, DWORD *lpReserved, DWORD *lpType, uint8_t *lpData, DWORD *lpcbData);
__declspec(dllimport) LONG RegCloseKey(HKEY hKey);
__declspec(dllimport) void ExitProcess(DWORD uExitCode);

static void write_str(HANDLE out, const char *s) {
    DWORD n = 0;
    while (s[n]) n++;
    DWORD w = 0;
    if (n > 0) WriteFile(out, s, n, &w, (void *)0);
}

static void write_wstr_ascii(HANDLE out, const WCHAR *ws) {
    char buf[256];
    DWORD n = 0;
    while (ws[n] && n + 1 < sizeof(buf)) {
        WCHAR ch = ws[n];
        buf[n] = (ch >= 0x20 && ch <= 0x7E) ? (char)ch : '?';
        n++;
    }
    buf[n] = '\0';
    write_str(out, buf);
}

static void write_u64(HANDLE out, uint64_t v) {
    char tmp[24];
    char rev[24];
    DWORD n = 0;
    if (v == 0) {
        tmp[n++] = '0';
    } else {
        while (v > 0 && n < 24) {
            tmp[n++] = (char)('0' + (v % 10));
            v /= 10;
        }
    }
    for (DWORD i = 0; i < n; i++) rev[i] = tmp[n - 1 - i];
    rev[n] = '\0';
    write_str(out, rev);
}

static void zero_bytes(uint8_t *p, DWORD n) {
    for (DWORD i = 0; i < n; i++) p[i] = 0;
}

void sysinfo_main(void) {
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    WCHAR wbuf[260];

    write_str(out, "roket Win32 System Info\n");
    write_str(out, "PID=");
    write_u64(out, (uint64_t)GetCurrentProcessId());
    write_str(out, "\n");

    write_str(out, "UptimeMs=");
    write_u64(out, GetTickCount64());
    write_str(out, "\n");

    zero_bytes((uint8_t *)wbuf, sizeof(wbuf));
    if (GetCurrentDirectoryW(260, wbuf) > 0) {
        write_str(out, "CWD=");
        write_wstr_ascii(out, wbuf);
        write_str(out, "\n");
    }

    static const WCHAR env_sysroot[] = { 'S','y','s','t','e','m','R','o','o','t',0 };
    zero_bytes((uint8_t *)wbuf, sizeof(wbuf));
    if (GetEnvironmentVariableW(env_sysroot, wbuf, 260) > 0) {
        write_str(out, "SystemRoot=");
        write_wstr_ascii(out, wbuf);
        write_str(out, "\n");
    }

    zero_bytes((uint8_t *)wbuf, sizeof(wbuf));
    if (GetModuleFileNameW((HANDLE)0, wbuf, 260) > 0) {
        write_str(out, "Image=");
        write_wstr_ascii(out, wbuf);
        write_str(out, "\n");
    }

    CONSOLE_SCREEN_BUFFER_INFO csbi;
    zero_bytes((uint8_t *)&csbi, sizeof(csbi));
    if (GetConsoleScreenBufferInfo(out, &csbi)) {
        write_str(out, "Console=");
        write_u64(out, (uint64_t)(csbi.dwSize.X > 0 ? csbi.dwSize.X : 0));
        write_str(out, "x");
        write_u64(out, (uint64_t)(csbi.dwSize.Y > 0 ? csbi.dwSize.Y : 0));
        write_str(out, "\n");
    }

    static const WCHAR reg_key[] = {
        'S','o','f','t','w','a','r','e','\\','M','i','c','r','o','s','o','f','t','\\',
        'W','i','n','d','o','w','s',' ','N','T','\\','C','u','r','r','e','n','t','V','e','r','s','i','o','n',0
    };
    static const WCHAR reg_val[] = { 'P','r','o','d','u','c','t','N','a','m','e',0 };
    HKEY hk = (HKEY)0;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, reg_key, 0, KEY_READ, &hk) == 0) {
        DWORD vtype = 0;
        DWORD vlen = sizeof(wbuf);
        zero_bytes((uint8_t *)wbuf, sizeof(wbuf));
        if (RegQueryValueExW(hk, reg_val, (DWORD *)0, &vtype, (uint8_t *)wbuf, &vlen) == 0 && vtype == REG_SZ) {
            write_str(out, "ProductName=");
            write_wstr_ascii(out, wbuf);
            write_str(out, "\n");
        } else {
            write_str(out, "ProductName=roket Hybrid Windows Personality\n");
        }
        RegCloseKey(hk);
    } else {
        write_str(out, "ProductName=roket Hybrid Windows Personality\n");
    }

    ExitProcess(0);
}

void _start(void) {
    sysinfo_main();
}
