#include <stdint.h>

typedef void *HANDLE;
typedef uint32_t DWORD;
typedef uint16_t WCHAR;

#define STD_INPUT_HANDLE  ((DWORD)-10)
#define STD_OUTPUT_HANDLE ((DWORD)-11)
#define INVALID_HANDLE_VALUE ((HANDLE)(uintptr_t)-1)
#define GENERIC_READ 0x80000000u
#define OPEN_EXISTING 3u

__declspec(dllimport) HANDLE GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) WCHAR *GetCommandLineW(void);
__declspec(dllimport) HANDLE CreateFileA(const char *lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode, void *lpSA, DWORD dwCreationDisp, DWORD dwFlags, HANDLE hTemplate);
__declspec(dllimport) int ReadFile(HANDLE hFile, void *lpBuffer, DWORD nBytes, DWORD *lpRead, void *lpOverlapped);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, DWORD nBytes, DWORD *lpWritten, void *lpOverlapped);
__declspec(dllimport) int CloseHandle(HANDLE hObject);
__declspec(dllimport) void ExitProcess(DWORD uExitCode);

static DWORD s_len(const char *s) {
    DWORD n = 0;
    while (s[n]) n++;
    return n;
}

static char to_lower(char c) {
    return (c >= 'A' && c <= 'Z') ? (char)(c + 32) : c;
}

static void write_all(HANDLE out, const char *buf, DWORD n) {
    DWORD w = 0;
    if (n > 0) WriteFile(out, buf, n, &w, (void *)0);
}

static void write_str(HANDLE out, const char *s) {
    write_all(out, s, s_len(s));
}

static int line_contains(const char *line, DWORD llen, const char *pat, DWORD plen, int icase) {
    if (plen == 0) return 1;
    if (plen > llen) return 0;
    for (DWORD i = 0; i + plen <= llen; i++) {
        DWORD j = 0;
        for (; j < plen; j++) {
            char a = line[i + j];
            char b = pat[j];
            if (icase) {
                a = to_lower(a);
                b = to_lower(b);
            }
            if (a != b) break;
        }
        if (j == plen) return 1;
    }
    return 0;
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

void findstr_main(void) {
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    char store[512];
    char *argv[16];
    int argc = parse_cmdline(GetCommandLineW(), store, argv);

    int icase = 0;
    int idx = 1;
    while (idx < argc && argv[idx][0] == '/' && (argv[idx][1] == 'i' || argv[idx][1] == 'I') && argv[idx][2] == '\0') {
        icase = 1;
        idx++;
    }
    if (idx >= argc) {
        write_str(out, "usage: findstr [/i] <pattern> [file]\n");
        ExitProcess(2);
    }

    const char *pat = argv[idx++];
    DWORD plen = s_len(pat);
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE);
    int opened = 0;
    if (idx < argc) {
        in = CreateFileA(argv[idx], GENERIC_READ, 1, (void *)0, OPEN_EXISTING, 0, (HANDLE)0);
        if (in == INVALID_HANDLE_VALUE || !in) {
            write_str(out, "findstr: cannot open file\n");
            ExitProcess(1);
        }
        opened = 1;
    }

    char buf[512];
    char line[512];
    DWORD llen = 0;
    DWORD matches = 0;
    for (;;) {
        DWORD got = 0;
        int ok = ReadFile(in, buf, sizeof(buf), &got, (void *)0);
        if (!ok || got == 0) break;
        for (DWORD i = 0; i < got; i++) {
            char c = buf[i];
            if (llen + 1 < sizeof(line)) line[llen++] = c;
            if (c == '\n') {
                if (line_contains(line, llen, pat, plen, icase)) {
                    write_all(out, line, llen);
                    matches++;
                }
                llen = 0;
            }
        }
    }
    if (llen > 0 && line_contains(line, llen, pat, plen, icase)) {
        write_all(out, line, llen);
        write_str(out, "\n");
        matches++;
    }

    if (opened) CloseHandle(in);
    ExitProcess(matches > 0 ? 0 : 1);
}

void _start(void) {
    findstr_main();
}
