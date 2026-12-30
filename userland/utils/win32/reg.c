#include <stdint.h>

typedef void *HANDLE;
typedef void *HKEY;
typedef uint32_t DWORD;
typedef int32_t LONG;
typedef uint16_t WCHAR;

#define STD_OUTPUT_HANDLE ((DWORD)-11)
#define HKEY_CLASSES_ROOT  ((HKEY)(uintptr_t)0x80000000u)
#define HKEY_CURRENT_USER  ((HKEY)(uintptr_t)0x80000001u)
#define HKEY_LOCAL_MACHINE ((HKEY)(uintptr_t)0x80000002u)
#define HKEY_USERS         ((HKEY)(uintptr_t)0x80000003u)
#define KEY_READ  0x20019u
#define KEY_WRITE 0x20006u
#define REG_SZ    1u
#define REG_DWORD 4u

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

static void write_str(HANDLE out, const char *s) {
    DWORD n = s_len(s);
    DWORD w = 0;
    if (n > 0) WriteFile(out, s, n, &w, (void *)0);
}

static void write_u32(HANDLE out, DWORD v) {
    char tmp[16];
    char rev[16];
    DWORD n = 0;
    if (v == 0) {
        tmp[n++] = '0';
    } else {
        while (v > 0 && n < 16) {
            tmp[n++] = (char)('0' + (v % 10));
            v /= 10;
        }
    }
    for (DWORD i = 0; i < n; i++) rev[i] = tmp[n - 1 - i];
    rev[n] = '\0';
    write_str(out, rev);
}

static DWORD parse_u32(const char *s) {
    DWORD v = 0;
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
        s += 2;
        while (*s) {
            char c = *s++;
            DWORD d = 0;
            if (c >= '0' && c <= '9') d = (DWORD)(c - '0');
            else if (c >= 'a' && c <= 'f') d = (DWORD)(c - 'a' + 10);
            else if (c >= 'A' && c <= 'F') d = (DWORD)(c - 'A' + 10);
            else break;
            v = (v << 4) | d;
        }
        return v;
    }
    while (*s >= '0' && *s <= '9') {
        v = v * 10u + (DWORD)(*s - '0');
        s++;
    }
    return v;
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

static HKEY split_root(const char *full, const char **subkey_out) {
    const char *sep = full;
    while (*sep && *sep != '\\') sep++;
    char root[16];
    DWORD rlen = 0;
    while (full + rlen < sep && rlen + 1 < sizeof(root)) {
        root[rlen] = full[rlen];
        rlen++;
    }
    root[rlen] = '\0';
    *subkey_out = (*sep == '\\') ? (sep + 1) : "";
    if (s_ieq(root, "HKLM") || s_ieq(root, "HKEY_LOCAL_MACHINE")) return HKEY_LOCAL_MACHINE;
    if (s_ieq(root, "HKCU") || s_ieq(root, "HKEY_CURRENT_USER")) return HKEY_CURRENT_USER;
    if (s_ieq(root, "HKCR") || s_ieq(root, "HKEY_CLASSES_ROOT")) return HKEY_CLASSES_ROOT;
    if (s_ieq(root, "HKU") || s_ieq(root, "HKEY_USERS")) return HKEY_USERS;
    return (HKEY)0;
}

void reg_main(void) {
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    char store[512];
    char *argv[16];
    int argc = parse_cmdline(GetCommandLineW(), store, argv);
    if (argc < 3) {
        write_str(out, "usage: reg <query|add> <ROOT\\SubKey> /v <Name> [/t REG_SZ|REG_DWORD /d <Data>]\n");
        ExitProcess(2);
    }

    const char *op = argv[1];
    const char *subkey = "";
    HKEY root = split_root(argv[2], &subkey);
    if (!root) {
        write_str(out, "reg: unsupported root key\n");
        ExitProcess(1);
    }

    const char *val_name = (const char *)0;
    const char *val_type_str = "REG_SZ";
    const char *val_data = (const char *)0;
    for (int i = 3; i < argc; i++) {
        if (s_ieq(argv[i], "/v") && i + 1 < argc) {
            val_name = argv[++i];
        } else if (s_ieq(argv[i], "/t") && i + 1 < argc) {
            val_type_str = argv[++i];
        } else if (s_ieq(argv[i], "/d") && i + 1 < argc) {
            val_data = argv[++i];
        }
    }
    if (!val_name) {
        write_str(out, "reg: missing /v <ValueName>\n");
        ExitProcess(2);
    }

    if (s_ieq(op, "query")) {
        HKEY hk = (HKEY)0;
        if (RegOpenKeyExA(root, subkey, 0, KEY_READ, &hk) != 0) {
            write_str(out, "reg: key not found\n");
            ExitProcess(1);
        }
        uint8_t buf[256];
        for (DWORD i = 0; i < sizeof(buf); i++) buf[i] = 0;
        DWORD vtype = 0;
        DWORD vlen = sizeof(buf) - 1;
        LONG st = RegQueryValueExA(hk, val_name, (DWORD *)0, &vtype, buf, &vlen);
        RegCloseKey(hk);
        if (st != 0) {
            write_str(out, "reg: value not found\n");
            ExitProcess(1);
        }
        write_str(out, val_name);
        if (vtype == REG_DWORD && vlen >= 4) {
            DWORD dv = (DWORD)buf[0] | ((DWORD)buf[1] << 8) | ((DWORD)buf[2] << 16) | ((DWORD)buf[3] << 24);
            write_str(out, "    REG_DWORD    ");
            write_u32(out, dv);
            write_str(out, "\n");
        } else {
            buf[vlen] = '\0';
            write_str(out, "    REG_SZ    ");
            write_str(out, (const char *)buf);
            write_str(out, "\n");
        }
        ExitProcess(0);
    }

    if (s_ieq(op, "add")) {
        if (!val_data) {
            write_str(out, "reg: missing /d <Data>\n");
            ExitProcess(2);
        }
        HKEY hk = (HKEY)0;
        DWORD disp = 0;
        if (RegCreateKeyExA(root, subkey, 0, (const char *)0, 0, KEY_WRITE, (void *)0, &hk, &disp) != 0) {
            write_str(out, "reg: failed to create/open key\n");
            ExitProcess(1);
        }
        LONG st = 0;
        if (s_ieq(val_type_str, "REG_DWORD")) {
            DWORD dv = parse_u32(val_data);
            st = RegSetValueExA(hk, val_name, 0, REG_DWORD, (const uint8_t *)&dv, 4);
        } else {
            DWORD len = s_len(val_data) + 1;
            st = RegSetValueExA(hk, val_name, 0, REG_SZ, (const uint8_t *)val_data, len);
        }
        RegCloseKey(hk);
        if (st != 0) {
            write_str(out, "reg: failed to set value\n");
            ExitProcess(1);
        }
        write_str(out, "The operation completed successfully.\n");
        ExitProcess(0);
    }

    write_str(out, "reg: unknown command\n");
    ExitProcess(2);
}

void _start(void) {
    reg_main();
}
