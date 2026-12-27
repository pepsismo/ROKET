/* Standard Win32 C application compiled WITHOUT `-nostdlib`!
 * Uses real MinGW `__tmainCRTStartup` -> `int main(int argc, char **argv)`,
 * `<stdio.h>`, `<stdlib.h>`, `<string.h>` (backed by `/c/Windows/System32/msvcrt.dll`)
 * and `<winreg.h>` (backed by `advapi32.dll` -> `/c/Windows/System32/config/system.reg`). */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#include <winreg.h>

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

    printf("[TEST:win32-std-crt] PASS (mingw-crt-main+msvcrt+stdio+advapi32-reg)\n");
    free(buf);
    return 0;
}
