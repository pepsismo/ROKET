#include <stdint.h>

typedef void *HANDLE;
typedef void *HKEY;
typedef uint32_t DWORD;
typedef int32_t LONG;
typedef uint16_t WCHAR;

#define STD_OUTPUT_HANDLE  ((DWORD)-11)
#define HKEY_LOCAL_MACHINE ((HKEY)(uintptr_t)0x80000002u)
#define KEY_READ           0x20019u
#define KEY_WRITE          0x20006u
#define REG_SZ             1u
#define REG_DWORD          4u

__declspec(dllimport) HANDLE GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) WCHAR *GetCommandLineW(void);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, DWORD nBytes, DWORD *lpWritten, void *lpOverlapped);
__declspec(dllimport) LONG RegCreateKeyExA(HKEY hKey, const char *lpSubKey, DWORD Reserved, const char *lpClass, DWORD dwOptions, DWORD samDesired, void *lpSA, HKEY *phkResult, DWORD *lpdwDisp);
__declspec(dllimport) LONG RegOpenKeyExA(HKEY hKey, const char *lpSubKey, DWORD ulOptions, DWORD samDesired, HKEY *phkResult);
__declspec(dllimport) LONG RegSetValueExA(HKEY hKey, const char *lpValueName, DWORD Reserved, DWORD dwType, const uint8_t *lpData, DWORD cbData);
__declspec(dllimport) LONG RegQueryValueExA(HKEY hKey, const char *lpValueName, DWORD *lpReserved, DWORD *lpType, uint8_t *lpData, DWORD *lpcbData);
__declspec(dllimport) LONG RegCloseKey(HKEY hKey);
__declspec(dllimport) void ExitProcess(DWORD uExitCode);

static DWORD s_len(const char *s) {
    DWORD n = 0;
    while (s[n]) n++;
    return n;
}

static char to_lower(char c) {
    return (c >= 'A' && c <= 'Z') ? (char)(c + 32) : c;
}

static int s_ieq(const char *a, const char *b) {
    while (*a && *b) {
        if (to_lower(*a) != to_lower(*b)) return 0;
        a++;
        b++;
    }
    return *a == '\0' && *b == '\0';
}

static void s_append(char *dst, const char *src, DWORD cap) {
    DWORD i = s_len(dst);
    DWORD j = 0;
    while (src[j] && i + 1 < cap) {
        dst[i++] = src[j++];
    }
    dst[i] = '\0';
}

static void write_str(HANDLE out, const char *s) {
    DWORD w = 0;
    WriteFile(out, s, s_len(s), &w, (void *)0);
}

static int parse_cmdline(const WCHAR *cmd, char store[512], char *argv[16]) {
    int argc = 0;
    DWORD sp = 0;
    DWORD i = 0;
    while (cmd[i] && argc < 16) {
        while (cmd[i] == ' ' || cmd[i] == '\t') i++;
        if (!cmd[i]) break;
        int quoted = 0;
        if (cmd[i] == '"') {
            quoted = 1;
            i++;
        }
        argv[argc++] = &store[sp];
        while (cmd[i] && sp + 1 < 512) {
            if (quoted && cmd[i] == '"') {
                i++;
                break;
            }
            if (!quoted && (cmd[i] == ' ' || cmd[i] == '\t')) break;
            store[sp++] = (cmd[i] < 128) ? (char)cmd[i] : '?';
            i++;
        }
        if (sp < 512) store[sp++] = '\0';
    }
    return argc;
}

static void make_svc_path(const char *name, char out[160]) {
    out[0] = '\0';
    s_append(out, "SYSTEM\\CurrentControlSet\\Services\\", 160);
    s_append(out, name, 160);
}

void _start(void) {
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    char store[512];
    char *argv[16];
    int argc = parse_cmdline(GetCommandLineW(), store, argv);
    if (argc < 3) {
        write_str(out, "usage: sc <query|create|start|stop> <ServiceName> [binPath= <Path>]\n");
        ExitProcess(2);
    }

    const char *op = argv[1];
    const char *svc = argv[2];
    char path[160];
    make_svc_path(svc, path);

    if (s_ieq(op, "query")) {
        HKEY hk = (HKEY)0;
        if (RegOpenKeyExA(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &hk) != 0) {
            write_str(out, "[SC] OpenService FAILED: service not found\n");
            ExitProcess(1);
        }
        char state[64] = "UNKNOWN";
        char image[128] = "";
        DWORD typ = 0, cb = sizeof(state) - 1;
        if (RegQueryValueExA(hk, "State", (DWORD *)0, &typ, (uint8_t *)state, &cb) == 0) {
            state[cb] = '\0';
        }
        cb = sizeof(image) - 1;
        if (RegQueryValueExA(hk, "ImagePath", (DWORD *)0, &typ, (uint8_t *)image, &cb) == 0) {
            image[cb] = '\0';
        }
        RegCloseKey(hk);
        write_str(out, "SERVICE_NAME: ");
        write_str(out, svc);
        write_str(out, "\n        STATE              : ");
        write_str(out, state);
        write_str(out, "\n        BINARY_PATH_NAME   : ");
        write_str(out, image);
        write_str(out, "\n");
        ExitProcess(0);
    } else if (s_ieq(op, "create")) {
        const char *bin_path = "";
        for (int i = 3; i + 1 < argc; i++) {
            if (s_ieq(argv[i], "binPath=")) {
                bin_path = argv[i + 1];
            }
        }
        HKEY hk = (HKEY)0;
        DWORD disp = 0;
        if (RegCreateKeyExA(HKEY_LOCAL_MACHINE, path, 0, (const char *)0, 0, KEY_WRITE, (void *)0, &hk, &disp) != 0) {
            write_str(out, "[SC] CreateService FAILED\n");
            ExitProcess(1);
        }
        DWORD start_manual = 3;
        RegSetValueExA(hk, "DisplayName", 0, REG_SZ, (const uint8_t *)svc, s_len(svc) + 1);
        RegSetValueExA(hk, "ImagePath", 0, REG_SZ, (const uint8_t *)bin_path, s_len(bin_path) + 1);
        RegSetValueExA(hk, "Start", 0, REG_DWORD, (const uint8_t *)&start_manual, sizeof(start_manual));
        RegSetValueExA(hk, "State", 0, REG_SZ, (const uint8_t *)"STOPPED", 8);
        RegCloseKey(hk);
        write_str(out, "[SC] CreateService SUCCESS\n");
        ExitProcess(0);
    } else if (s_ieq(op, "start") || s_ieq(op, "stop")) {
        HKEY hk = (HKEY)0;
        if (RegOpenKeyExA(HKEY_LOCAL_MACHINE, path, 0, KEY_WRITE, &hk) != 0) {
            write_str(out, "[SC] OpenService FAILED\n");
            ExitProcess(1);
        }
        const char *new_state = s_ieq(op, "start") ? "RUNNING" : "STOPPED";
        RegSetValueExA(hk, "State", 0, REG_SZ, (const uint8_t *)new_state, s_len(new_state) + 1);
        RegCloseKey(hk);
        write_str(out, "SERVICE_NAME: ");
        write_str(out, svc);
        write_str(out, "\n        STATE              : ");
        write_str(out, new_state);
        write_str(out, "\n");
        ExitProcess(0);
    }

    write_str(out, "[SC] unknown command\n");
    ExitProcess(2);
}
