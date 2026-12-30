#include <stdint.h>
#include <stddef.h>

typedef uint32_t DWORD;
typedef uint64_t ULONGLONG;
typedef int32_t BOOL;
typedef void *HANDLE;
typedef void *LPVOID;
typedef const char *LPCSTR;
typedef const uint16_t *LPCWSTR;

#define STD_INPUT_HANDLE     ((DWORD)-10)
#define STD_OUTPUT_HANDLE    ((DWORD)-11)
#define INVALID_HANDLE_VALUE ((HANDLE)(intptr_t)-1)
#define WAIT_OBJECT_0        0U
#define WAIT_TIMEOUT         258U
#define ERROR_BROKEN_PIPE    109U
#define ERROR_ALREADY_EXISTS 183U
#define GENERIC_READ         0x80000000U
#define GENERIC_WRITE        0x40000000U
#define CREATE_ALWAYS        2U
#define OPEN_EXISTING        3U
#define HEAP_ZERO_MEMORY     0x00000008U
#define FILE_ATTRIBUTE_DIRECTORY 0x00000010U
#define FILE_ATTRIBUTE_ARCHIVE   0x00000020U
#define INVALID_FILE_ATTRIBUTES  0xFFFFFFFFU
#define PAGE_READONLY            0x02U
#define PAGE_READWRITE           0x04U
#define PAGE_WRITECOPY           0x08U
#define FILE_MAP_COPY            0x00000001U
#define FILE_MAP_WRITE           0x00000002U
#define FILE_MAP_READ            0x00000004U

typedef struct {
    DWORD dwFileAttributes;
    DWORD ftTimes[6];
    DWORD nFileSizeHigh;
    DWORD nFileSizeLow;
    DWORD dwReserved0;
    DWORD dwReserved1;
    char  cFileName[260];
    char  cAlternateFileName[14];
} WIN32_FIND_DATAA;

typedef struct {
    HANDLE hProcess;
    HANDLE hThread;
    DWORD  dwProcessId;
    DWORD  dwThreadId;
} PROCESS_INFORMATION;

/* Pure Win32 API imports from kernel32.dll */
__declspec(dllimport) HANDLE GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) LPCWSTR GetCommandLineW(void);
__declspec(dllimport) DWORD GetCurrentProcessId(void);
__declspec(dllimport) DWORD GetCurrentThreadId(void);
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
__declspec(dllimport) BOOL RemoveDirectoryA(LPCSTR lpPathName);
__declspec(dllimport) BOOL DeleteFileA(LPCSTR lpFileName);
__declspec(dllimport) BOOL MoveFileA(LPCSTR lpExistingFileName, LPCSTR lpNewFileName);
__declspec(dllimport) DWORD SetFilePointer(HANDLE hFile, int32_t lDistanceToMove, int32_t *lpDistanceToMoveHigh, DWORD dwMoveMethod);
__declspec(dllimport) BOOL SetEndOfFile(HANDLE hFile);
__declspec(dllimport) DWORD GetEnvironmentVariableA(LPCSTR lpName, char *lpBuffer, DWORD nSize);
__declspec(dllimport) DWORD GetFileAttributesA(LPCSTR lpFileName);
__declspec(dllimport) HANDLE FindFirstFileA(LPCSTR lpFileName, WIN32_FIND_DATAA *lpFindFileData);
__declspec(dllimport) BOOL FindNextFileA(HANDLE hFindFile, WIN32_FIND_DATAA *lpFindFileData);
__declspec(dllimport) BOOL FindClose(HANDLE hFindFile);
__declspec(dllimport) BOOL CreateProcessA(
    LPCSTR lpApplicationName,
    char *lpCommandLine,
    void *lpProcessAttributes,
    void *lpThreadAttributes,
    BOOL bInheritHandles,
    DWORD dwCreationFlags,
    void *lpEnvironment,
    LPCSTR lpCurrentDirectory,
    void *lpStartupInfo,
    PROCESS_INFORMATION *lpProcessInformation
);
__declspec(dllimport) DWORD WaitForSingleObject(HANDLE hHandle, DWORD dwMilliseconds);
__declspec(dllimport) BOOL GetExitCodeProcess(HANDLE hProcess, DWORD *lpExitCode);
__declspec(dllimport) HANDLE CreateThread(
    void *lpThreadAttributes,
    size_t dwStackSize,
    DWORD (*lpStartAddress)(LPVOID),
    LPVOID lpParameter,
    DWORD dwCreationFlags,
    DWORD *lpThreadId
);
__declspec(dllimport) __attribute__((noreturn)) void ExitThread(DWORD dwExitCode);
__declspec(dllimport) BOOL CreatePipe(HANDLE *hReadPipe, HANDLE *hWritePipe, void *lpPipeAttributes, DWORD nSize);
__declspec(dllimport) HANDLE CreateEventA(void *lpEventAttributes, BOOL bManualReset, BOOL bInitialState, LPCSTR lpName);
__declspec(dllimport) BOOL SetEvent(HANDLE hEvent);
__declspec(dllimport) BOOL ResetEvent(HANDLE hEvent);
__declspec(dllimport) HANDLE CreateFileMappingA(
    HANDLE hFile,
    void *lpFileMappingAttributes,
    DWORD flProtect,
    DWORD dwMaximumSizeHigh,
    DWORD dwMaximumSizeLow,
    LPCSTR lpName
);
__declspec(dllimport) LPVOID MapViewOfFile(
    HANDLE hFileMappingObject,
    DWORD dwDesiredAccess,
    DWORD dwFileOffsetHigh,
    DWORD dwFileOffsetLow,
    size_t dwNumberOfBytesToMap
);
__declspec(dllimport) BOOL FlushViewOfFile(const void *lpBaseAddress, size_t dwNumberOfBytesToFlush);
__declspec(dllimport) BOOL UnmapViewOfFile(const void *lpBaseAddress);
__declspec(dllimport) __attribute__((noreturn)) void ExitProcess(uint32_t uExitCode);
__declspec(dllimport) uint64_t roket_dll_mix(uint64_t a, uint64_t b);

static DWORD c_strlen(const char *s) {
    DWORD n = 0;
    while (s[n] != '\0') n++;
    return n;
}

/* Demand-paged ~70 KiB Win64 stack probe across 20 call frames (each <4 KiB so
 * `-nostdlib` MinGW doesn't require `___chkstk_ms`), verifying `GS_BASE` (`TEB`)
 * survives `swapgs` across 16+ Ring 3 `#PF` stack growth faults! */
static __attribute__((noinline)) DWORD win32_probe_demand_stack(DWORD depth, DWORD expected_pid) {
    volatile uint8_t frame_buf[3584];
    frame_buf[0] = (uint8_t)(depth ^ 0x3CU);
    frame_buf[3583] = (uint8_t)(depth ^ 0xC3U);
    if (GetCurrentProcessId() != expected_pid) {
        return 0xBAD00001U;
    }
    DWORD child_acc = 0;
    if (depth > 1) {
        child_acc = win32_probe_demand_stack(depth - 1, expected_pid);
        if (child_acc >= 0xBAD00000U) return child_acc;
    }
    if (frame_buf[0] != (uint8_t)(depth ^ 0x3CU) || frame_buf[3583] != (uint8_t)(depth ^ 0xC3U)) {
        return 0xBAD00002U;
    }
    return child_acc + frame_buf[0] + frame_buf[3583];
}

typedef struct {
    DWORD expected_pid;
    DWORD main_tid;
    volatile DWORD worker_tid;
    volatile DWORD worker_last_err;
    volatile DWORD magic_sum;
} WinThreadTestCtx;

static DWORD win32_worker_entry(LPVOID param) {
    WinThreadTestCtx *ctx = (WinThreadTestCtx *)param;
    DWORD my_pid = GetCurrentProcessId();
    DWORD my_tid = GetCurrentThreadId();
    if (my_pid != ctx->expected_pid || my_tid == 0 || my_tid == ctx->main_tid) {
        return 1;
    }
    /* Mutate worker's own TEB.LastErrorValue (`gs:[0x68]`) — must NOT clobber main thread's TEB! */
    SetLastError(0xCAFE1234U);
    Sleep(10);
    ctx->worker_tid = my_tid;
    ctx->worker_last_err = GetLastError();
    __atomic_store_n(&ctx->magic_sum, 0x57494E54U, __ATOMIC_RELEASE);
    return 0;
}

static int cmdline_has_pipe_tag(LPCWSTR w) {
    if (!w) return 0;
    for (size_t i = 0; w[i] != 0; i++) {
        if (w[i] == '-' && w[i + 1] == '-' && w[i + 2] == 'p' && w[i + 3] == 'i'
            && w[i + 4] == 'p' && w[i + 5] == 'e' && w[i + 6] == '-' && w[i + 7] == 't') {
            return 1;
        }
    }
    return 0;
}

static int cmdline_has_crash_av(LPCWSTR w) {
    if (!w) return 0;
    for (size_t i = 0; w[i] != 0; i++) {
        if (w[i] == '-' && w[i + 1] == '-' && w[i + 2] == 'c' && w[i + 3] == 'r'
            && w[i + 4] == 'a' && w[i + 5] == 's' && w[i + 6] == 'h') {
            return 1;
        }
    }
    return 0;
}

typedef struct { uint64_t ptr; } SRWLOCK;
typedef struct { uint64_t ptr; } CONDITION_VARIABLE;
typedef struct {
    DWORD dwFileAttributes;
    uint32_t ftCreationTime[2];
    uint32_t ftLastAccessTime[2];
    uint32_t ftLastWriteTime[2];
    DWORD nFileSizeHigh;
    DWORD nFileSizeLow;
} WIN32_FILE_ATTRIBUTE_DATA;
typedef struct {
    DWORD dwFileAttributes;
    uint32_t ftCreationTime[2];
    uint32_t ftLastAccessTime[2];
    uint32_t ftLastWriteTime[2];
    DWORD nFileSizeHigh;
    DWORD nFileSizeLow;
    DWORD dwReserved0;
    DWORD dwReserved1;
    uint16_t cFileName[260];
    uint16_t cAlternateFileName[14];
} WIN32_FIND_DATAW;
typedef struct {
    uint16_t wProcessorArchitecture;
    uint16_t wReserved;
    DWORD dwPageSize;
    void *lpMinimumApplicationAddress;
    void *lpMaximumApplicationAddress;
    uint64_t dwActiveProcessorMask;
    DWORD dwNumberOfProcessors;
    DWORD dwProcessorType;
    DWORD dwAllocationGranularity;
    uint16_t wProcessorLevel;
    uint16_t wProcessorRevision;
} SYSTEM_INFO;

__declspec(dllimport) void InitializeSRWLock(SRWLOCK *lock);
__declspec(dllimport) void AcquireSRWLockExclusive(SRWLOCK *lock);
__declspec(dllimport) void ReleaseSRWLockExclusive(SRWLOCK *lock);
__declspec(dllimport) int TryAcquireSRWLockExclusive(SRWLOCK *lock);
__declspec(dllimport) void InitializeConditionVariable(CONDITION_VARIABLE *cv);
__declspec(dllimport) int SleepConditionVariableSRW(CONDITION_VARIABLE *cv, SRWLOCK *lock, DWORD ms, DWORD flags);
__declspec(dllimport) void WakeConditionVariable(CONDITION_VARIABLE *cv);
__declspec(dllimport) DWORD WaitForMultipleObjects(DWORD count, const HANDLE *handles, int waitAll, DWORD ms);
__declspec(dllimport) int QueryPerformanceCounter(int64_t *count);
__declspec(dllimport) int QueryPerformanceFrequency(int64_t *freq);
__declspec(dllimport) void GetSystemInfo(SYSTEM_INFO *info);
__declspec(dllimport) void *HeapReAlloc(HANDLE hHeap, DWORD flags, void *mem, size_t bytes);
__declspec(dllimport) char *GetCommandLineA(void);
__declspec(dllimport) int GetFileAttributesExA(const char *path, int level, void *data);
__declspec(dllimport) DWORD GetFullPathNameA(const char *name, DWORD cap, char *buf, char **filePart);
__declspec(dllimport) HANDLE FindFirstFileW(const uint16_t *pat, WIN32_FIND_DATAW *data);
__declspec(dllimport) int FindNextFileW(HANDLE h, WIN32_FIND_DATAW *data);
__declspec(dllimport) int DuplicateHandle(HANDLE srcProc, HANDLE src, HANDLE dstProc, HANDLE *dst, DWORD access, int inherit, DWORD opts);
__declspec(dllimport) int SetFilePointerEx(HANDLE h, int64_t dist, int64_t *newPos, DWORD method);
__declspec(dllimport) int GetFileSizeEx(HANDLE h, int64_t *size);

static SRWLOCK g_srw;
static CONDITION_VARIABLE g_cv;
static volatile int g_cv_ready = 0;

static DWORD cv_worker_thread(void *param) {
    (void)param;
    Sleep(5);
    AcquireSRWLockExclusive(&g_srw);
    g_cv_ready = 1;
    WakeConditionVariable(&g_cv);
    ReleaseSRWLockExclusive(&g_srw);
    return 0;
}

void win32_main(void) {
    HANDLE hOut = GetStdHandle(STD_OUTPUT_HANDLE);
    if (hOut == NULL || hOut == INVALID_HANDLE_VALUE) ExitProcess(1);

    LPCWSTR cmd = GetCommandLineW();
    if (cmd == NULL || cmd[0] == 0) ExitProcess(2);

    if (cmdline_has_crash_av(cmd)) {
        volatile DWORD *bad = (volatile DWORD *)(uintptr_t)0x23450000ULL;
        *bad = 0xDEADC0DEU;
        ExitProcess(0);
    }

    /* Pipeline stage 2 mode: `echo hello-from-linux | win32_app --pipe-tag | mac_app --pipe-verify` */
    if (cmdline_has_pipe_tag(cmd)) {
        HANDLE hIn = GetStdHandle(STD_INPUT_HANDLE);
        if (hIn == NULL || hIn == INVALID_HANDLE_VALUE) ExitProcess(70);
        char pbuf[128];
        DWORD total = 0;
        while (total < 96) {
            DWORD got = 0;
            BOOL ok = ReadFile(hIn, pbuf + total, 96 - total, &got, NULL);
            if (!ok || got == 0) break;
            total += got;
        }
        if (GetLastError() != ERROR_BROKEN_PIPE) ExitProcess(71);
        while (total > 0 && (pbuf[total - 1] == '\n' || pbuf[total - 1] == '\r')) total--;
        const char *tag = "+win32-pe\n";
        for (DWORD i = 0; tag[i] != '\0'; i++) {
            pbuf[total++] = tag[i];
        }
        DWORD pw = 0;
        if (!WriteFile(hOut, pbuf, total, &pw, NULL) || pw != total) ExitProcess(72);
        ExitProcess(0);
    }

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

    /* 3d. PEB Environment (GetEnvironmentVariableA), GetFileAttributesA, FindFirstFileA, RemoveDirectoryA, CreateProcessA! */
    char env_val[64];
    DWORD elen = GetEnvironmentVariableA("PROGRAMFILES", env_val, sizeof(env_val));
    if (elen != 16 || env_val[0] != 'C' || env_val[3] != 'P' || env_val[11] != 'F') ExitProcess(34);
    elen = GetEnvironmentVariableA("systemroot", env_val, sizeof(env_val)); /* case-insensitive! */
    if (elen != 10 || env_val[3] != 'W') ExitProcess(35);

    if (GetFileAttributesA("C:\\Program Files\\RoketDemo") != FILE_ATTRIBUTE_DIRECTORY) ExitProcess(36);
    if (GetFileAttributesA("C:\\Program Files\\RoketDemo\\config.json") != FILE_ATTRIBUTE_ARCHIVE) ExitProcess(37);
    if (GetFileAttributesA("C:\\Program Files\\RoketDemo\\missing.xyz") != INVALID_FILE_ATTRIBUTES) ExitProcess(38);

    WIN32_FIND_DATAA ffd;
    HANDLE hFind = FindFirstFileA("C:\\Program Files\\RoketDemo\\*", &ffd);
    if (hFind == INVALID_HANDLE_VALUE) ExitProcess(39);
    int saw_cfg = 0;
    do {
        if (ffd.cFileName[0] == 'c' && ffd.cFileName[7] == 'j' && ffd.nFileSizeLow == 19) {
            saw_cfg = 1;
        }
    } while (FindNextFileA(hFind, &ffd));
    if (!FindClose(hFind) || !saw_cfg) ExitProcess(40);

    (void)RemoveDirectoryA("C:\\Temp\\WinEmptyDir");
    if (!CreateDirectoryA("C:\\Temp\\WinEmptyDir", NULL)) ExitProcess(41);
    if (!RemoveDirectoryA("C:\\Temp\\WinEmptyDir")) ExitProcess(42);

    /* Launch a Linux ELF64 child process ("Z:\bin\hello.elf") from Windows CreateProcessA + WaitForSingleObject! */
    char child_cmd[] = "Z:\\bin\\hello.elf";
    uint8_t dummy_si[104] = {0};
    PROCESS_INFORMATION pi = {0, 0, 0, 0};
    if (!CreateProcessA(NULL, child_cmd, NULL, NULL, 0, 0, NULL, "C:\\Temp", dummy_si, &pi)
        || pi.hProcess == NULL || pi.dwProcessId == 0) {
        ExitProcess(43);
    }
    if (WaitForSingleObject(pi.hProcess, 0xFFFFFFFFU) != 0) ExitProcess(44);
    if (!CloseHandle(pi.hProcess) || !CloseHandle(pi.hThread)) ExitProcess(45);

    if (!HeapFree(hHeap, 0, buf)) ExitProcess(10);

    /* 4. GetTickCount64 + Sleep(12) */
    ULONGLONG t0 = GetTickCount64();
    Sleep(12);
    ULONGLONG t1 = GetTickCount64();
    if (t1 <= t0) ExitProcess(11);

    /* 5. Call real external PE32+ roket_ext.dll loaded dynamically from FAT32! */
    if (roket_dll_mix(10, 32) != 1039ULL) ExitProcess(13);

    /* 6. Fase 5: CreatePipe + ReadFile EOF (ERROR_BROKEN_PIPE) & CreateEventA (auto/manual/named) + WaitForSingleObject! */
    HANDLE hPipeR = NULL;
    HANDLE hPipeW = NULL;
    if (!CreatePipe(&hPipeR, &hPipeW, NULL, 0) || hPipeR == NULL || hPipeW == NULL) ExitProcess(46);
    DWORD pwritten = 0;
    if (!WriteFile(hPipeW, "win32-pipe-ok", 13, &pwritten, NULL) || pwritten != 13) ExitProcess(47);
    if (!CloseHandle(hPipeW)) ExitProcess(48);
    char pipe_rx[32];
    DWORD pread = 0;
    if (!ReadFile(hPipeR, pipe_rx, sizeof(pipe_rx), &pread, NULL) || pread != 13 || pipe_rx[0] != 'w') {
        ExitProcess(49);
    }
    if (ReadFile(hPipeR, pipe_rx, sizeof(pipe_rx), &pread, NULL) != 0 || pread != 0
        || GetLastError() != ERROR_BROKEN_PIPE) {
        ExitProcess(50);
    }
    if (!CloseHandle(hPipeR)) ExitProcess(51);

    /* Auto-reset event: unsignaled timeout, SetEvent, single atomic consumption */
    HANDLE hAuto = CreateEventA(NULL, 0, 0, NULL);
    if (hAuto == NULL) ExitProcess(52);
    if (WaitForSingleObject(hAuto, 0) != WAIT_TIMEOUT) ExitProcess(53);
    if (WaitForSingleObject(hAuto, 12) != WAIT_TIMEOUT) ExitProcess(54);
    if (!SetEvent(hAuto)) ExitProcess(55);
    if (WaitForSingleObject(hAuto, 0) != WAIT_OBJECT_0) ExitProcess(56);
    if (WaitForSingleObject(hAuto, 0) != WAIT_TIMEOUT) ExitProcess(57);
    CloseHandle(hAuto);

    /* Named manual-reset event: ERROR_ALREADY_EXISTS on second open + shared state + ResetEvent */
    HANDLE hMan1 = CreateEventA(NULL, 1, 1, "RoketPhase5Event");
    if (hMan1 == NULL) ExitProcess(58);
    HANDLE hMan2 = CreateEventA(NULL, 1, 0, "RoketPhase5Event");
    if (hMan2 == NULL || GetLastError() != ERROR_ALREADY_EXISTS) ExitProcess(59);
    if (WaitForSingleObject(hMan1, 0) != WAIT_OBJECT_0) ExitProcess(60);
    if (WaitForSingleObject(hMan2, 0) != WAIT_OBJECT_0) ExitProcess(61); /* manual-reset stays signaled */
    if (!ResetEvent(hMan1)) ExitProcess(62);
    if (WaitForSingleObject(hMan2, 0) != WAIT_TIMEOUT) ExitProcess(63);
    CloseHandle(hMan1);
    CloseHandle(hMan2);

    /* 7. Etapa 1: ~70 KiB demand-paged stack (#PF preserving TEB GS_BASE) & CreateThread + WaitForSingleObject! */
    DWORD main_pid = GetCurrentProcessId();
    DWORD main_tid = GetCurrentThreadId();
    if (main_tid == 0) ExitProcess(64);
    DWORD stack_sum = win32_probe_demand_stack(20, main_pid);
    if (stack_sum >= 0xBAD00000U || stack_sum == 0) ExitProcess(65);

    SetLastError(0x11112222U);
    WinThreadTestCtx wctx = { main_pid, main_tid, 0, 0, 0 };
    DWORD spawned_tid = 0;
    HANDLE hThread = CreateThread(NULL, 65536, win32_worker_entry, &wctx, 0, &spawned_tid);
    if (hThread == NULL || spawned_tid == 0 || spawned_tid == main_tid) ExitProcess(66);
    if (WaitForSingleObject(hThread, 0xFFFFFFFFU) != WAIT_OBJECT_0) ExitProcess(67);
    /* Waiting a second time on an exited Win32 thread handle must remain signaled (level-triggered)! */
    if (WaitForSingleObject(hThread, 0) != WAIT_OBJECT_0) ExitProcess(68);
    if (wctx.worker_tid != spawned_tid || wctx.worker_last_err != 0xCAFE1234U
        || __atomic_load_n(&wctx.magic_sum, __ATOMIC_ACQUIRE) != 0x57494E54U) {
        ExitProcess(69);
    }
    /* Main thread's TEB.LastErrorValue must remain untouched by worker thread! */
    if (GetLastError() != 0x11112222U) ExitProcess(73);
    SetLastError(0);
    if (!CloseHandle(hThread)) ExitProcess(74);

    /* 8. Etapa 2: CreateFileMappingA + MapViewOfFile (FILE_MAP_COPY & FILE_MAP_WRITE) + FlushViewOfFile + UnmapViewOfFile! */
    HANDLE hMFile = CreateFileA(
        "C:\\Temp\\win32_section.bin",
        GENERIC_READ | GENERIC_WRITE,
        0,
        NULL,
        CREATE_ALWAYS,
        0,
        NULL
    );
    if (hMFile == INVALID_HANDLE_VALUE) ExitProcess(75);
    DWORD mw = 0;
    if (!WriteFile(hMFile, "win-sec-initial!", 16, &mw, NULL) || mw != 16) ExitProcess(76);

    HANDLE hSec = CreateFileMappingA(hMFile, NULL, PAGE_READWRITE, 0, 0, NULL);
    if (hSec == NULL) ExitProcess(77);
    /* Close hMFile BEFORE mapping/flushing to prove SectionObject retains file backing! */
    if (!CloseHandle(hMFile)) ExitProcess(78);

    /* Copy-on-write view (FILE_MAP_COPY): mutations stay private */
    char *cowView = (char *)MapViewOfFile(hSec, FILE_MAP_COPY, 0, 0, 0);
    if (cowView == NULL || cowView[0] != 'w' || cowView[15] != '!') ExitProcess(79);
    cowView[0] = 'Q';
    if (!UnmapViewOfFile(cowView)) ExitProcess(80);

    /* Shared writable view (FILE_MAP_WRITE): close hSec while view is mapped, mutate, FlushViewOfFile(0), UnmapViewOfFile! */
    char *rwView = (char *)MapViewOfFile(hSec, FILE_MAP_WRITE, 0, 0, 0);
    if (rwView == NULL || rwView[0] != 'w') ExitProcess(81);
    if (!CloseHandle(hSec)) ExitProcess(82);
    rwView[0] = 'W';
    rwView[1] = '6';
    rwView[2] = '4';
    if (!FlushViewOfFile(rwView, 0)) ExitProcess(83);
    if (!UnmapViewOfFile(rwView)) ExitProcess(84);

    HANDLE hVerify = CreateFileA("C:\\Temp\\win32_section.bin", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (hVerify == INVALID_HANDLE_VALUE) ExitProcess(85);
    char vbuf[16] = {0};
    DWORD vr = 0;
    if (!ReadFile(hVerify, vbuf, 16, &vr, NULL) || vr != 16
        || vbuf[0] != 'W' || vbuf[1] != '6' || vbuf[2] != '4' || vbuf[3] != '-') {
        ExitProcess(86);
    }
    CloseHandle(hVerify);

    /* Named pagefile-backed section (`INVALID_HANDLE_VALUE` + `ERROR_ALREADY_EXISTS`) */
    HANDLE hAnon1 = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, "RoketNamedSection");
    if (hAnon1 == NULL) ExitProcess(87);
    HANDLE hAnon2 = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, "RoketNamedSection");
    if (hAnon2 == NULL || GetLastError() != ERROR_ALREADY_EXISTS) ExitProcess(88);
    uint32_t *sv1 = (uint32_t *)MapViewOfFile(hAnon1, FILE_MAP_WRITE, 0, 0, 4096);
    if (sv1 == NULL) ExitProcess(89);
    sv1[0] = 0x53454332U;
    if (!FlushViewOfFile(sv1, 4096) || !UnmapViewOfFile(sv1)) ExitProcess(90);
    uint32_t *sv2 = (uint32_t *)MapViewOfFile(hAnon2, FILE_MAP_READ, 0, 0, 4096);
    if (sv2 == NULL || sv2[0] != 0x53454332U) ExitProcess(91);
    if (!UnmapViewOfFile(sv2)) ExitProcess(92);
    CloseHandle(hAnon1);
    CloseHandle(hAnon2);

    /* Fase 1: Ring 3 PE32+ fault isolation + GetExitCodeProcess == STATUS_ACCESS_VIOLATION (0xC0000005)! */
    PROCESS_INFORMATION av_pi = { NULL, NULL, 0, 0 };
    uint8_t av_si[104] = {0};
    char av_cmd[] = "C:\\Windows\\System32\\win32_app.exe --crash-av";
    if (!CreateProcessA(NULL, av_cmd, NULL, NULL, 0, 0, NULL, NULL, av_si, &av_pi) || av_pi.hProcess == NULL) {
        ExitProcess(93);
    }
    if (WaitForSingleObject(av_pi.hProcess, 5000) != 0) ExitProcess(94);
    DWORD av_code = 0;
    if (!GetExitCodeProcess(av_pi.hProcess, &av_code) || av_code != 0xC0000005U) {
        ExitProcess(95);
    }
    CloseHandle(av_pi.hProcess);
    CloseHandle(av_pi.hThread);

    /* Phase 2: SRWLOCK + CONDITION_VARIABLE + WaitForMultipleObjects + QPC + GetSystemInfo + HeapReAlloc + File/Path APIs */
    InitializeSRWLock(&g_srw);
    InitializeConditionVariable(&g_cv);
    g_cv_ready = 0;
    if (!TryAcquireSRWLockExclusive(&g_srw)) ExitProcess(101);
    ReleaseSRWLockExclusive(&g_srw);

    DWORD cv_tid = 0;
    HANDLE hCvThr = CreateThread(NULL, 0, cv_worker_thread, NULL, 0, &cv_tid);
    if (!hCvThr) ExitProcess(102);
    AcquireSRWLockExclusive(&g_srw);
    while (!g_cv_ready) {
        if (!SleepConditionVariableSRW(&g_cv, &g_srw, 3000, 0)) ExitProcess(103);
    }
    ReleaseSRWLockExclusive(&g_srw);
    WaitForSingleObject(hCvThr, 3000);
    CloseHandle(hCvThr);

    HANDLE he1 = CreateEventA(NULL, 1, 0, NULL);
    HANDLE he2 = CreateEventA(NULL, 1, 1, NULL);
    HANDLE hpair[2] = { he1, he2 };
    if (WaitForMultipleObjects(2, hpair, 0, 1000) != 1) ExitProcess(104);
    CloseHandle(he1);
    CloseHandle(he2);

    int64_t qpc = 0, qpf = 0;
    if (!QueryPerformanceFrequency(&qpf) || qpf <= 0) ExitProcess(105);
    if (!QueryPerformanceCounter(&qpc) || qpc < 0) ExitProcess(106);

    SYSTEM_INFO si = {0};
    GetSystemInfo(&si);
    if (si.dwPageSize != 4096 || si.dwNumberOfProcessors != 4) ExitProcess(107);

    HANDLE hh = GetProcessHeap();
    uint8_t *hm = (uint8_t *)HeapAlloc(hh, 0, 32);
    if (!hm) ExitProcess(108);
    hm[0] = 0x5Au;
    hm[31] = 0xA5u;
    uint8_t *hm2 = (uint8_t *)HeapReAlloc(hh, 0, hm, 128);
    if (!hm2 || hm2[0] != 0x5Au || hm2[31] != 0xA5u) ExitProcess(109);
    HeapFree(hh, 0, hm2);

    char *cmd_a = GetCommandLineA();
    if (!cmd_a || cmd_a[0] == 0) ExitProcess(110);

    WIN32_FILE_ATTRIBUTE_DATA fad = {0};
    if (!GetFileAttributesExA("C:\\Windows\\System32\\win32_app.exe", 0, &fad) || fad.nFileSizeLow == 0) ExitProcess(111);
    char full_p[260];
    for (int zi = 0; zi < (int)sizeof(full_p); zi++) ((volatile uint8_t *)full_p)[zi] = 0;
    char *leaf_p = NULL;
    if (GetFullPathNameA("C:\\Windows\\System32\\win32_app.exe", sizeof(full_p), full_p, &leaf_p) == 0 || !leaf_p) ExitProcess(112);

    static const uint16_t wpat[] = { 'C',':','\\','W','i','n','d','o','w','s','\\','S','y','s','t','e','m','3','2','\\','*',0 };
    WIN32_FIND_DATAW fdw;
    for (int zi = 0; zi < (int)sizeof(fdw); zi++) ((volatile uint8_t *)&fdw)[zi] = 0;
    HANDLE hfw = FindFirstFileW(wpat, &fdw);
    if (hfw == INVALID_HANDLE_VALUE || fdw.cFileName[0] == 0) ExitProcess(113);
    (void)FindNextFileW(hfw, &fdw);
    FindClose(hfw);

    HANDLE hDupOut = NULL;
    if (!DuplicateHandle((HANDLE)(intptr_t)-1, hOut, (HANDLE)(intptr_t)-1, &hDupOut, 0, 0, 2) || !hDupOut) ExitProcess(114);
    CloseHandle(hDupOut);

    const char *msg = "[TEST:win32-k32] PASS (kernel32.dll+roket_ext.dll+SRWLOCK+CV+WFMO+QPC+SysInfo+HeapReAlloc+FindW+DupHandle)\n";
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
