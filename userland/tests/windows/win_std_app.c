/* Standard Win32 C application compiled WITHOUT `-nostdlib`!
 * Uses real MinGW `__tmainCRTStartup` -> `int main(int argc, char **argv)`,
 * `<stdio.h>`, `<stdlib.h>`, `<string.h>` (backed by `/c/Windows/System32/msvcrt.dll`)
 * and `<winreg.h>` (backed by `advapi32.dll` -> `/c/Windows/System32/config/system.reg`). */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <winreg.h>

static int cmp_ints(const void *a, const void *b) {
    int va = *(const int *)a;
    int vb = *(const int *)b;
    return (va > vb) - (va < vb);
}

static int g_atexit_ok = 0;
static void on_win_atexit(void) {
    g_atexit_ok = 1;
}

int main(int argc, char **argv) {
    if (argc < 2 || argv[0] == NULL || strcmp(argv[1], "--from-shell") != 0) {
        return 10;
    }

    /* 1. Test CRT malloc / realloc / snprintf / free */
    char *buf = (char *)malloc(32);
    if (!buf) return 11;
    strcpy(buf, "roket-crt");
    buf = (char *)realloc(buf, 128);
    if (!buf || strncmp(buf, "roket-crt", 9) != 0) return 12;
    int formatted = snprintf(buf, 128, "crt-ok:%s:argc=%d", argv[1], argc);
    if (formatted <= 10 || strstr(buf, "--from-shell") == NULL) return 13;

    /* 2. Test CRT stdio (`fopen` / `fread` / `fwrite` / `fclose`) reading the file written by Linux Rust `std`! */
    FILE *in_fp = fopen("C:\\Temp\\rust_std_out.txt", "rb");
    if (!in_fp) return 14;
    char cross_buf[64];
    memset(cross_buf, 0, sizeof(cross_buf));
    size_t got = fread(cross_buf, 1, sizeof(cross_buf) - 1, in_fp);
    fclose(in_fp);
    if (got != 21 || strcmp(cross_buf, "rust-std-to-msvcrt-ok") != 0) {
        return 15;
    }

    FILE *out_fp = fopen("C:\\Temp\\msvcrt_stdio.txt", "wb");
    if (!out_fp) return 16;
    if (fwrite(buf, 1, strlen(buf), out_fp) != strlen(buf)) return 17;
    fclose(out_fp);

    /* 3. Test persistent Windows Registry (`advapi32.dll` -> `/c/Windows/System32/config/system.reg`) */
    HKEY hNT = NULL;
    if (RegOpenKeyExA(
            HKEY_LOCAL_MACHINE,
            "Software\\Microsoft\\Windows NT\\CurrentVersion",
            0,
            KEY_READ,
            &hNT
        ) != ERROR_SUCCESS || hNT == NULL) {
        return 18;
    }
    char prod[64];
    DWORD prod_type = 0;
    DWORD prod_len = sizeof(prod);
    if (RegQueryValueExA(hNT, "productname", NULL, &prod_type, (LPBYTE)prod, &prod_len) != ERROR_SUCCESS
        || prod_type != REG_SZ || strstr(prod, "roket") == NULL) {
        return 19;
    }
    RegCloseKey(hNT);

    HKEY hApp = NULL;
    DWORD disp = 0;
    if (RegCreateKeyExA(
            HKEY_LOCAL_MACHINE,
            "Software\\Roket\\Etapa3",
            0,
            NULL,
            0,
            KEY_ALL_ACCESS,
            NULL,
            &hApp,
            &disp
        ) != ERROR_SUCCESS || hApp == NULL) {
        return 20;
    }
    const char *ver = "msvcrt+advapi32-v3";
    if (RegSetValueExA(hApp, "Runtime", 0, REG_SZ, (const BYTE *)ver, (DWORD)strlen(ver) + 1) != ERROR_SUCCESS) {
        return 21;
    }
    DWORD build_num = 2026U;
    if (RegSetValueExA(hApp, "Build", 0, REG_DWORD, (const BYTE *)&build_num, sizeof(build_num)) != ERROR_SUCCESS) {
        return 22;
    }
    RegCloseKey(hApp);

    /* Re-open via `RegOpenKeyExA` (case-insensitive path!) and verify values */
    HKEY hCheck = NULL;
    if (RegOpenKeyExA(HKEY_LOCAL_MACHINE, "software\\roket\\etapa3", 0, KEY_READ, &hCheck) != ERROR_SUCCESS) {
        return 23;
    }
    char rt_val[64];
    DWORD rt_len = sizeof(rt_val);
    DWORD rt_type = 0;
    if (RegQueryValueExA(hCheck, "runtime", NULL, &rt_type, (LPBYTE)rt_val, &rt_len) != ERROR_SUCCESS
        || rt_type != REG_SZ || strcmp(rt_val, ver) != 0) {
        return 24;
    }
    DWORD got_build = 0;
    DWORD b_len = sizeof(got_build);
    if (RegQueryValueExA(hCheck, "Build", NULL, &rt_type, (LPBYTE)&got_build, &b_len) != ERROR_SUCCESS
        || rt_type != REG_DWORD || got_build != 2026U) {
        return 25;
    }
    if (RegDeleteValueA(hCheck, "Build") != ERROR_SUCCESS) return 26;
    if (RegQueryValueExA(hCheck, "Build", NULL, NULL, NULL, NULL) != ERROR_FILE_NOT_FOUND) return 27;
    RegCloseKey(hCheck);

    /* 4. Fase 3: NLS UTF-8 <-> UTF-16LE (`MultiByteToWideChar` + `WideCharToMultiByte` with surrogate pairs!) */
    const char *utf8_src = "Roket-Unicode-\xC3\xB1-\xF0\x9F\x9A\x80"; /* "Roket-Unicode-ñ-🚀" */
    WCHAR wconv[64];
    int wneeded = MultiByteToWideChar(CP_UTF8, 0, utf8_src, -1, NULL, 0);
    if (wneeded != 19) return 28; /* 16 BMP + 2 surrogate units for 🚀 + 1 NUL */
    if (MultiByteToWideChar(CP_UTF8, 0, utf8_src, -1, wconv, 64) != wneeded) return 29;
    char roundtrip[64];
    int mb_needed = WideCharToMultiByte(CP_UTF8, 0, wconv, -1, NULL, 0, NULL, NULL);
    if (mb_needed != (int)strlen(utf8_src) + 1) return 30;
    if (WideCharToMultiByte(CP_UTF8, 0, wconv, -1, roundtrip, sizeof(roundtrip), NULL, NULL) != mb_needed
        || strcmp(roundtrip, utf8_src) != 0) {
        return 31;
    }

    /* 5. Unicode File, Directory, Environment & Registry (`*W`) APIs */
    CreateDirectoryW(L"C:\\Temp\\WideDir", NULL);
    if (GetFileAttributesW(L"C:\\Temp\\WideDir") != FILE_ATTRIBUTE_DIRECTORY) return 32;
    HANDLE hw = CreateFileW(
        L"C:\\Temp\\WideDir\\unicode_ok.txt",
        GENERIC_WRITE | GENERIC_READ,
        0,
        NULL,
        CREATE_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        NULL
    );
    if (hw == INVALID_HANDLE_VALUE) return 33;
    DWORD wbytes = 0;
    if (!WriteFile(hw, utf8_src, (DWORD)strlen(utf8_src), &wbytes, NULL) || wbytes != (DWORD)strlen(utf8_src)) {
        return 34;
    }
    CloseHandle(hw);
    if (GetFileAttributesW(L"C:\\Temp\\WideDir\\unicode_ok.txt") != FILE_ATTRIBUTE_ARCHIVE) return 35;

    WCHAR prev_cwd[128];
    DWORD prev_cwd_len = GetCurrentDirectoryW(128, prev_cwd);
    if (prev_cwd_len == 0) return 36;
    if (!SetCurrentDirectoryW(L"C:\\Temp\\WideDir")) return 37;
    WCHAR cur_cwd[128];
    if (GetCurrentDirectoryW(128, cur_cwd) == 0 || wcsstr(cur_cwd, L"WideDir") == NULL) return 38;
    SetCurrentDirectoryW(prev_cwd);
    if (!DeleteFileW(L"C:\\Temp\\WideDir\\unicode_ok.txt")) return 39;

    WCHAR sysroot_w[128];
    DWORD sr_len = GetEnvironmentVariableW(L"SystemRoot", sysroot_w, 128);
    if (sr_len == 0 || wcsstr(sysroot_w, L"Windows") == NULL) return 40;

    HKEY hWideKey = NULL;
    if (RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            L"Software\\Roket\\UnicodeW",
            0,
            NULL,
            0,
            KEY_ALL_ACCESS,
            NULL,
            &hWideKey,
            NULL
        ) != ERROR_SUCCESS || hWideKey == NULL) {
        return 41;
    }
    const WCHAR *wide_greeting = L"Hola-Win32-UTF16";
    DWORD wide_cb = (DWORD)((wcslen(wide_greeting) + 1) * sizeof(WCHAR));
    if (RegSetValueExW(hWideKey, L"Greeting", 0, REG_SZ, (const BYTE *)wide_greeting, wide_cb) != ERROR_SUCCESS) {
        return 42;
    }
    WCHAR wide_readback[64];
    DWORD wide_rb_cb = sizeof(wide_readback);
    DWORD wide_type = 0;
    if (RegQueryValueExW(hWideKey, L"Greeting", NULL, &wide_type, (LPBYTE)wide_readback, &wide_rb_cb) != ERROR_SUCCESS
        || wide_type != REG_SZ || wcscmp(wide_readback, wide_greeting) != 0) {
        return 43;
    }
    /* Verify cross-compatibility: value written via `RegSetValueExW` is readable via `RegQueryValueExA`! */
    char ansi_rb[64];
    DWORD ansi_cb = sizeof(ansi_rb);
    if (RegQueryValueExA(hWideKey, "Greeting", NULL, &wide_type, (LPBYTE)ansi_rb, &ansi_cb) != ERROR_SUCCESS
        || strcmp(ansi_rb, "Hola-Win32-UTF16") != 0) {
        return 44;
    }
    if (RegDeleteValueW(hWideKey, L"Greeting") != ERROR_SUCCESS) return 45;
    RegCloseKey(hWideKey);

    /* 6. Win32 Console APIs (`GetConsoleMode`, `GetConsoleScreenBufferInfo`, `WriteConsoleW`) */
    HANDLE hConOut = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD con_mode = 0;
    if (!GetConsoleMode(hConOut, &con_mode) || (con_mode & ENABLE_PROCESSED_OUTPUT) == 0) return 46;
    CONSOLE_SCREEN_BUFFER_INFO csbi;
    if (!GetConsoleScreenBufferInfo(hConOut, &csbi) || csbi.dwSize.X < 80 || csbi.dwSize.Y < 24) {
        return 47;
    }

    /* 7. Runtime Dynamic DLL loading (`LoadLibraryW(L"roket_ext.dll")` + `GetProcAddress` + `GetModuleFileNameW`) */
    if (GetModuleHandleW(L"roket_ext.dll") != NULL) return 48; /* NOT loaded at startup! */
    HMODULE hExt = LoadLibraryW(L"roket_ext.dll");
    if (hExt == NULL) return 49;
    if (GetModuleHandleW(L"ROKET_EXT") != hExt) return 50;
    WCHAR ext_path[260];
    DWORD ext_plen = GetModuleFileNameW(hExt, ext_path, 260);
    if (ext_plen == 0 || wcsstr(ext_path, L"roket_ext.dll") == NULL) return 51;
    WCHAR self_path[260];
    if (GetModuleFileNameW(NULL, self_path, 260) == 0 || wcsstr(self_path, L"win_std_app.exe") == NULL) {
        return 52;
    }
    typedef uint64_t (*roket_mix_fn)(uint64_t, uint64_t);
    roket_mix_fn fn_by_name = (roket_mix_fn)(void *)GetProcAddress(hExt, "roket_dll_mix");
    roket_mix_fn fn_by_ord = (roket_mix_fn)(void *)GetProcAddress(hExt, (LPCSTR)(uintptr_t)1);
    if (fn_by_name == NULL || fn_by_ord != fn_by_name) return 53;
    if (fn_by_name(4ULL, 13ULL) != 420ULL) return 54;
    FreeLibrary(hExt);

    /* 8. Phase 3: UCRT extensions (qsort/bsearch, strtol, _stricmp, strdup, fgets, _errno, atexit) & API Sets */
    int arr[5] = { 42, 7, 19, 3, 25 };
    qsort(arr, 5, sizeof(int), cmp_ints);
    if (arr[0] != 3 || arr[4] != 42) return 56;
    int key = 19;
    int *found = (int *)bsearch(&key, arr, 5, sizeof(int), cmp_ints);
    if (!found || *found != 19) return 57;

    if (strtol("0x1a", NULL, 0) != 26) return 58;
    if (_stricmp("RoKeT", "roket") != 0) return 59;
    char *dup = _strdup("ucrt-ok");
    if (!dup || strcmp(dup, "ucrt-ok") != 0) return 60;
    free(dup);

    FILE *rf = fopen("C:\\Temp\\msvcrt_stdio.txt", "rb");
    if (!rf) return 61;
    char line_buf[128];
    if (!fgets(line_buf, (int)sizeof(line_buf), rf) || strstr(line_buf, "crt-ok") == NULL) {
        fclose(rf);
        return 62;
    }
    fclose(rf);

    int *ep = _errno();
    if (!ep) return 63;
    *ep = 0;
    atexit(on_win_atexit);

    HMODULE hApiCore = LoadLibraryA("api-ms-win-core-synch-l1-2-0.dll");
    if (!hApiCore || GetProcAddress(hApiCore, "AcquireSRWLockExclusive") == NULL) return 64;
    HMODULE hApiCrt = LoadLibraryA("api-ms-win-crt-string-l1-1-0.dll");
    if (!hApiCrt || GetProcAddress(hApiCrt, "qsort") == NULL) return 65;

    /* 9. Phase 4: Full Win32 Console APIs */
    if (GetConsoleCP() != 65001 || GetConsoleOutputCP() != 65001) return 66;
    if (!SetConsoleTitleA("roket-win32-con") || !SetConsoleTitleW(L"roket-win32-conW")) return 67;
    if (!SetConsoleCtrlHandler(NULL, 1)) return 68;

    CONSOLE_CURSOR_INFO cci = { 0, 0 };
    if (!GetConsoleCursorInfo(hConOut, &cci) || cci.dwSize == 0) return 69;
    cci.dwSize = 50;
    if (!SetConsoleCursorInfo(hConOut, &cci)) return 70;

    COORD pos = { 4, 2 };
    if (!SetConsoleCursorPosition(hConOut, pos)) return 71;
    if (!GetConsoleScreenBufferInfo(hConOut, &csbi)
        || csbi.dwCursorPosition.X != 4 || csbi.dwCursorPosition.Y != 2) {
        return 72;
    }
    if (!SetConsoleTextAttribute(hConOut, 0x000A)) return 73;
    if (!GetConsoleScreenBufferInfo(hConOut, &csbi) || csbi.wAttributes != 0x000A) return 74;
    if (!SetConsoleTextAttribute(hConOut, 0x0007)) return 75;

    HANDLE hConIn = GetStdHandle(STD_INPUT_HANDLE);
    DWORD nev = 99;
    if (!GetNumberOfConsoleInputEvents(hConIn, &nev)) return 76;
    INPUT_RECORD irec;
    DWORD nread = 99;
    if (!PeekConsoleInputW(hConIn, &irec, 1, &nread)) return 77;
    if (!FlushConsoleInputBuffer(hConIn)) return 78;

    /* 10. Phase 5: Real PE32+ system DLLs (shlwapi, shell32, ole32, dwmapi, comctl32) */
    HMODULE hShlwapi = LoadLibraryA("shlwapi.dll");
    if (!hShlwapi) return 79;
    typedef BOOL (*pPathFileExistsA)(const char *);
    typedef const char *(*pPathFindFileNameA)(const char *);
    typedef int (*pStrCmpICA)(const char *, const char *);
    pPathFileExistsA fnExists = (pPathFileExistsA)(void *)GetProcAddress(hShlwapi, "PathFileExistsA");
    pPathFindFileNameA fnFileName = (pPathFindFileNameA)(void *)GetProcAddress(hShlwapi, "PathFindFileNameA");
    pStrCmpICA fnCmpI = (pStrCmpICA)(void *)GetProcAddress(hShlwapi, "StrCmpICA");
    if (!fnExists || !fnFileName || !fnCmpI) return 80;
    if (!fnExists("C:\\Windows\\System32\\shlwapi.dll")) return 81;
    if (fnCmpI(fnFileName("C:\\Windows\\System32\\shlwapi.dll"), "SHLWAPI.DLL") != 0) return 82;

    HMODULE hShell32 = LoadLibraryA("shell32.dll");
    if (!hShell32) return 83;
    typedef int32_t (*pSHGetFolderPathA)(void *, int, HANDLE, DWORD, char *);
    typedef WCHAR **(*pCommandLineToArgvW)(const WCHAR *, int *);
    pSHGetFolderPathA fnGetFolder = (pSHGetFolderPathA)(void *)GetProcAddress(hShell32, "SHGetFolderPathA");
    pCommandLineToArgvW fnCmdArgv = (pCommandLineToArgvW)(void *)GetProcAddress(hShell32, "CommandLineToArgvW");
    if (!fnGetFolder || !fnCmdArgv) return 84;
    char sysdir[260];
    if (fnGetFolder(NULL, 0x25, NULL, 0, sysdir) != 0 || strcmp(sysdir, "C:\\Windows\\System32") != 0) return 85;
    int s32_argc = 0;
    WCHAR **s32_argv = fnCmdArgv(L"roket.exe --hello world", &s32_argc);
    if (!s32_argv || s32_argc != 3) return 86;

    HMODULE hOle32 = LoadLibraryA("ole32.dll");
    if (!hOle32) return 87;
    typedef int32_t (*pCoInitEx)(void *, DWORD);
    typedef void *(*pCoTaskAlloc)(size_t);
    typedef void (*pCoTaskFree)(void *);
    typedef void (*pCoUninit)(void);
    pCoInitEx fnCoInit = (pCoInitEx)(void *)GetProcAddress(hOle32, "CoInitializeEx");
    pCoTaskAlloc fnCoAlloc = (pCoTaskAlloc)(void *)GetProcAddress(hOle32, "CoTaskMemAlloc");
    pCoTaskFree fnCoFree = (pCoTaskFree)(void *)GetProcAddress(hOle32, "CoTaskMemFree");
    pCoUninit fnCoUninit = (pCoUninit)(void *)GetProcAddress(hOle32, "CoUninitialize");
    if (!fnCoInit || !fnCoAlloc || !fnCoFree || !fnCoUninit) return 88;
    if (fnCoInit(NULL, 0) != 0) return 89;
    void *cm = fnCoAlloc(64);
    if (!cm) return 90;
    fnCoFree(cm);
    fnCoUninit();

    HMODULE hDwmapi = LoadLibraryA("dwmapi.dll");
    if (!hDwmapi) return 91;
    typedef int32_t (*pDwmIsComp)(BOOL *);
    typedef int32_t (*pDwmSetAttr)(void *, DWORD, const void *, DWORD);
    pDwmIsComp fnDwmComp = (pDwmIsComp)(void *)GetProcAddress(hDwmapi, "DwmIsCompositionEnabled");
    pDwmSetAttr fnDwmAttr = (pDwmSetAttr)(void *)GetProcAddress(hDwmapi, "DwmSetWindowAttribute");
    BOOL dwm_en = 0;
    if (!fnDwmComp || !fnDwmAttr || fnDwmComp(&dwm_en) != 0 || dwm_en != 1) return 92;
    if (fnDwmAttr(NULL, 20, &dwm_en, sizeof(dwm_en)) != 0) return 93;

    HMODULE hComctl = LoadLibraryA("comctl32.dll");
    if (!hComctl) return 94;
    typedef BOOL (*pInitCCEx)(const void *);
    pInitCCEx fnInitCC = (pInitCCEx)(void *)GetProcAddress(hComctl, "InitCommonControlsEx");
    uint32_t icc[2] = { 8, 0xFF };
    if (!fnInitCC || !fnInitCC(icc)) return 95;

    const WCHAR *pass_w = L"\x1b[0m\r\n[TEST:win32-std-crt] PASS (mingw-crt+ucrt+apisets+console-phase4+sysdlls5+advapi32-reg)\n";
    DWORD wc_written = 0;
    if (!WriteConsoleW(hConOut, pass_w, (DWORD)wcslen(pass_w), &wc_written, NULL)
        || wc_written != (DWORD)wcslen(pass_w)) {
        return 55;
    }
    free(buf);
    return 0;
}
