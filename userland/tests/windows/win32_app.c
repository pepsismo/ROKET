#include <stdint.h>
#include <stddef.h>

typedef uint32_t DWORD;
typedef uint64_t ULONGLONG;
typedef int32_t BOOL;
typedef void *HANDLE;
typedef void *LPVOID;
typedef const char *LPCSTR;
typedef const uint16_t *LPCWSTR;

#define STD_OUTPUT_HANDLE    ((DWORD)-11)
#define INVALID_HANDLE_VALUE ((HANDLE)(intptr_t)-1)
#define GENERIC_READ         0x80000000U
#define GENERIC_WRITE        0x40000000U
#define CREATE_ALWAYS        2U
#define OPEN_EXISTING        3U
#define HEAP_ZERO_MEMORY     0x00000008U

/* Pure Win32 API imports from kernel32.dll */
__declspec(dllimport) HANDLE GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) LPCWSTR GetCommandLineW(void);
__declspec(dllimport) DWORD GetCurrentProcessId(void);
__declspec(dllimport) DWORD GetLastError(void);
__declspec(dllimport) void SetLastError(DWORD dwErrCode);
__declspec(dllimport) HANDLE GetProcessHeap(void);
__declspec(dllimport) LPVOID HeapAlloc(HANDLE hHeap, DWORD dwFlags, size_t dwBytes);
__declspec(dllimport) BOOL HeapFree(HANDLE hHeap, DWORD dwFlags, LPVOID lpMem);
__declspec(dllimport) void Sleep(DWORD dwMilliseconds);
__declspec(dllimport) ULONGLONG GetTickCount64(void);
__declspec(dllimport) HANDLE CreateFileA(
    LPCSTR lpFileName,
    DWORD dwDesiredAccess,
    DWORD dwShareMode,
    void *lpSecurityAttributes,
    DWORD dwCreationDisposition,
    DWORD dwFlagsAndAttributes,
    HANDLE hTemplateFile
);
__declspec(dllimport) BOOL ReadFile(
    HANDLE hFile,
    void *lpBuffer,
    DWORD nNumberOfBytesToRead,
    DWORD *lpNumberOfBytesRead,
    void *lpOverlapped
);
__declspec(dllimport) BOOL WriteFile(
    HANDLE hFile,
    const void *lpBuffer,
    DWORD nNumberOfBytesToWrite,
    DWORD *lpNumberOfBytesWritten,
    void *lpOverlapped
);
__declspec(dllimport) BOOL CloseHandle(HANDLE hObject);
__declspec(dllimport) DWORD GetCurrentDirectoryA(DWORD nBufferLength, char *lpBuffer);
__declspec(dllimport) BOOL SetCurrentDirectoryA(LPCSTR lpPathName);
__declspec(dllimport) BOOL CreateDirectoryA(LPCSTR lpPathName, void *lpSecurityAttributes);
__declspec(dllimport) BOOL DeleteFileA(LPCSTR lpFileName);
__declspec(dllimport) BOOL MoveFileA(LPCSTR lpExistingFileName, LPCSTR lpNewFileName);
__declspec(dllimport) DWORD SetFilePointer(HANDLE hFile, int32_t lDistanceToMove, int32_t *lpDistanceToMoveHigh, DWORD dwMoveMethod);
__declspec(dllimport) BOOL SetEndOfFile(HANDLE hFile);
__declspec(dllimport) __attribute__((noreturn)) void ExitProcess(uint32_t uExitCode);
__declspec(dllimport) uint64_t roket_dll_mix(uint64_t a, uint64_t b);

static DWORD c_strlen(const char *s) {
    DWORD n = 0;
    while (s[n] != '\0') n++;
    return n;
}

__attribute__((used)) static void win32_main(void) {
    HANDLE hOut = GetStdHandle(STD_OUTPUT_HANDLE);
    if (hOut == NULL || hOut == INVALID_HANDLE_VALUE) ExitProcess(1);

    LPCWSTR cmd = GetCommandLineW();
    if (cmd == NULL || cmd[0] == 0) ExitProcess(2);

    if (GetCurrentProcessId() == 0) ExitProcess(3);

    /* 1. TEB LastError fast-path */
    SetLastError(0x12345678U);
    if (GetLastError() != 0x12345678U) ExitProcess(4);
    SetLastError(0);

    /* 2. PEB ProcessHeap + HeapAlloc(HEAP_ZERO_MEMORY) + HeapFree */
    HANDLE hHeap = GetProcessHeap();
    if (hHeap == NULL) ExitProcess(5);
    uint8_t *buf = (uint8_t *)HeapAlloc(hHeap, HEAP_ZERO_MEMORY, 256);
    if (buf == NULL || buf[0] != 0 || buf[255] != 0) ExitProcess(6);

    /* 3. Hybrid VFS: read C:\Windows\system.ini (/c) AND Z:\boot\limine\limine.conf (/) */
    HANDLE hIni = CreateFileA(
        "C:\\Windows\\system.ini",
        GENERIC_READ,
        0,
        NULL,
        OPEN_EXISTING,
        0,
        NULL
    );
    if (hIni == INVALID_HANDLE_VALUE) ExitProcess(7);
    DWORD nread = 0;
    if (!ReadFile(hIni, buf, 64, &nread, NULL) || nread < 7 || buf[0] != '[') {
        ExitProcess(8);
    }
    if (!CloseHandle(hIni)) ExitProcess(9);

    HANDLE hFile = CreateFileA(
        "Z:\\boot\\limine\\limine.conf",
        GENERIC_READ,
        0,
        NULL,
        OPEN_EXISTING,
        0,
        NULL
    );
    if (hFile == INVALID_HANDLE_VALUE) ExitProcess(14);
    nread = 0;
    if (!ReadFile(hFile, buf, 64, &nread, NULL) || nread < 8 || buf[0] != 't') {
        ExitProcess(15);
    }
    if (!CloseHandle(hFile)) ExitProcess(16);

    /* 3b. SetCurrentDirectoryA("C:\\Temp") + GetCurrentDirectoryA + relative write to WIN32.TXT */
    if (!SetCurrentDirectoryA("C:\\Temp")) ExitProcess(17);
    char cwd_dos[64];
    DWORD clen = GetCurrentDirectoryA(sizeof(cwd_dos), cwd_dos);
    if (clen != 7 || cwd_dos[0] != 'C' || cwd_dos[1] != ':' || cwd_dos[2] != '\\'
        || cwd_dos[3] != 'T' || cwd_dos[6] != 'p') {
        ExitProcess(18);
    }
    HANDLE hOutTxt = CreateFileA("WIN32.TXT", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (hOutTxt == INVALID_HANDLE_VALUE) ExitProcess(19);
    const char *note = "win32-c-drive-ok\n";
    DWORD nwritten = 0;
    if (!WriteFile(hOutTxt, note, 17, &nwritten, NULL) || nwritten != 17) ExitProcess(20);
    if (!CloseHandle(hOutTxt)) ExitProcess(21);

    /* 3c. Installer pattern on C:\Program Files\RoketDemo (VFAT LFN + SetEndOfFile + MoveFileA)! */
    (void)CreateDirectoryA("C:\\Program Files\\RoketDemo", NULL);
    if (!SetCurrentDirectoryA("C:\\Program Files\\RoketDemo")) ExitProcess(22);
    (void)DeleteFileA("config.json");
    HANDLE hStage = CreateFileA(
        "config.json.tmp",
        GENERIC_READ | GENERIC_WRITE,
        0,
        NULL,
        CREATE_ALWAYS,
        0,
        NULL
    );
    if (hStage == INVALID_HANDLE_VALUE) ExitProcess(23);
    const char *raw_cfg = "{\"app\":\"roket-v1\"}\nTRAILING_EXTRA_BYTES";
    if (!WriteFile(hStage, raw_cfg, 39, &nwritten, NULL) || nwritten != 39) ExitProcess(24);
    if (SetFilePointer(hStage, 19, NULL, 0 /* FILE_BEGIN */) != 19) ExitProcess(25);
    if (!SetEndOfFile(hStage)) ExitProcess(26);
    if (!CloseHandle(hStage)) ExitProcess(27);

    if (!MoveFileA("config.json.tmp", "config.json")) ExitProcess(28);
    /* MoveFileA onto an existing target without replace must fail (0) */
    HANDLE hDup = CreateFileA("dup.tmp", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (hDup == INVALID_HANDLE_VALUE) ExitProcess(29);
    CloseHandle(hDup);
    if (MoveFileA("dup.tmp", "config.json") != 0) ExitProcess(30);
    if (!DeleteFileA("dup.tmp")) ExitProcess(31);

    HANDLE hCheck = CreateFileA("config.json", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (hCheck == INVALID_HANDLE_VALUE) ExitProcess(32);
    nread = 0;
    if (!ReadFile(hCheck, buf, 64, &nread, NULL) || nread != 19 || buf[0] != '{' || buf[17] != '}') {
        ExitProcess(33);
    }
    CloseHandle(hCheck);

    if (!HeapFree(hHeap, 0, buf)) ExitProcess(10);

    /* 4. GetTickCount64 + Sleep(12) */
    ULONGLONG t0 = GetTickCount64();
    Sleep(12);
    ULONGLONG t1 = GetTickCount64();
    if (t1 <= t0) ExitProcess(11);

    /* 5. Call real external PE32+ roket_ext.dll loaded dynamically from FAT32! */
    if (roket_dll_mix(10, 32) != 1039ULL) ExitProcess(13);

    const char *msg = "[TEST:win32-k32] PASS (kernel32.dll+System32/roket_ext.dll C:+Z:+LFN+MoveFileA+SetEndOfFile+DLL)\n";
    DWORD len = c_strlen(msg);
    DWORD written = 0;
    if (!WriteFile(hOut, msg, len, &written, NULL) || written != len) {
        ExitProcess(12);
    }

    ExitProcess(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "andq $-16, %rsp\n\t"
        "subq $32, %rsp\n\t"
        "call win32_main\n\t"
        "ud2\n\t"
    );
}
