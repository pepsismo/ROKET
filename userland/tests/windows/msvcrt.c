#include <stdint.h>
#include <stddef.h>
#include <stdarg.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef void    *HANDLE;
typedef void    *LPVOID;
typedef const char *LPCSTR;
typedef const uint16_t *LPCWSTR;

#define STD_INPUT_HANDLE     ((DWORD)-10)
#define STD_OUTPUT_HANDLE    ((DWORD)-11)
#define STD_ERROR_HANDLE     ((DWORD)-12)
#define INVALID_HANDLE_VALUE ((HANDLE)(intptr_t)-1)
#define GENERIC_READ         0x80000000U
#define GENERIC_WRITE        0x40000000U
#define CREATE_ALWAYS        2U
#define OPEN_EXISTING        3U
#define OPEN_ALWAYS          4U
#define HEAP_ZERO_MEMORY     0x00000008U

__declspec(dllimport) HANDLE GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) LPCWSTR GetCommandLineW(void);
__declspec(dllimport) HANDLE GetProcessHeap(void);
__declspec(dllimport) LPVOID HeapAlloc(HANDLE hHeap, DWORD dwFlags, size_t dwBytes);
__declspec(dllimport) BOOL HeapFree(HANDLE hHeap, DWORD dwFlags, LPVOID lpMem);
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
__declspec(dllimport) DWORD SetFilePointer(
    HANDLE hFile,
    int32_t lDistanceToMove,
    int32_t *lpDistanceToMoveHigh,
    DWORD dwMoveMethod
);
__declspec(dllimport) BOOL CloseHandle(HANDLE hObject);
__declspec(dllimport) BOOL DeleteFileA(LPCSTR lpFileName);
__declspec(dllimport) BOOL MoveFileA(LPCSTR lpExistingFileName, LPCSTR lpNewFileName);
__declspec(dllimport) DWORD GetEnvironmentVariableA(LPCSTR lpName, char *lpBuffer, DWORD nSize);
__declspec(dllimport) uint64_t GetTickCount64(void);
__declspec(dllimport) HANDLE CreateThread(
    void *lpThreadAttributes,
    size_t dwStackSize,
    uint32_t (*lpStartAddress)(void *),
    void *lpParameter,
    DWORD dwCreationFlags,
    DWORD *lpThreadId
);
__declspec(dllimport) __attribute__((noreturn)) void ExitThread(uint32_t dwExitCode);
__declspec(dllimport) __attribute__((noreturn)) void ExitProcess(uint32_t uExitCode);

/* ---------- String & Memory Primitives ---------- */

__declspec(dllexport) void *memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    for (size_t i = 0; i < n; i++) d[i] = s[i];
    return dst;
}

__declspec(dllexport) void *memmove(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    if (d < s || d >= s + n) {
        for (size_t i = 0; i < n; i++) d[i] = s[i];
    } else if (n > 0) {
        for (size_t i = n; i > 0; i--) d[i - 1] = s[i - 1];
    }
    return dst;
}

__declspec(dllexport) void *memset(void *dst, int c, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    uint8_t v = (uint8_t)c;
    for (size_t i = 0; i < n; i++) d[i] = v;
    return dst;
}

__declspec(dllexport) int memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *pa = (const uint8_t *)a;
    const uint8_t *pb = (const uint8_t *)b;
    for (size_t i = 0; i < n; i++) {
        if (pa[i] != pb[i]) return (int)pa[i] - (int)pb[i];
    }
    return 0;
}

__declspec(dllexport) size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n] != '\0') n++;
    return n;
}

__declspec(dllexport) char *strcpy(char *dst, const char *src) {
    size_t i = 0;
    while ((dst[i] = src[i]) != '\0') i++;
    return dst;
}

__declspec(dllexport) char *strncpy(char *dst, const char *src, size_t n) {
    size_t i = 0;
    while (i < n && src[i] != '\0') {
        dst[i] = src[i];
        i++;
    }
    while (i < n) dst[i++] = '\0';
    return dst;
}

__declspec(dllexport) char *strcat(char *dst, const char *src) {
    size_t dlen = strlen(dst);
    strcpy(dst + dlen, src);
    return dst;
}

__declspec(dllexport) int strcmp(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] != '\0' && a[i] == b[i]) i++;
    return (int)(uint8_t)a[i] - (int)(uint8_t)b[i];
}

__declspec(dllexport) int strncmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        if (a[i] != b[i] || a[i] == '\0') {
            return (int)(uint8_t)a[i] - (int)(uint8_t)b[i];
        }
    }
    return 0;
}

__declspec(dllexport) char *strchr(const char *s, int c) {
    char ch = (char)c;
    while (*s != '\0') {
        if (*s == ch) return (char *)s;
        s++;
    }
    return (ch == '\0') ? (char *)s : NULL;
}

__declspec(dllexport) char *strrchr(const char *s, int c) {
    const char *last = NULL;
    char ch = (char)c;
    while (*s != '\0') {
        if (*s == ch) last = s;
        s++;
    }
    return (ch == '\0') ? (char *)s : (char *)last;
}

__declspec(dllexport) char *strstr(const char *hay, const char *needle) {
    size_t nlen = strlen(needle);
    if (nlen == 0) return (char *)hay;
    for (size_t i = 0; hay[i] != '\0'; i++) {
        if (strncmp(hay + i, needle, nlen) == 0) return (char *)(hay + i);
    }
    return NULL;
}

__declspec(dllexport) int atoi(const char *s) {
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    int sign = 1;
    if (*s == '-') { sign = -1; s++; }
    else if (*s == '+') { s++; }
    int val = 0;
    while (*s >= '0' && *s <= '9') {
        val = val * 10 + (*s - '0');
        s++;
    }
    return val * sign;
}

/* ---------- Wide-Character String Routines (<wchar.h>) ---------- */

typedef uint16_t roket_wchar_t;

__declspec(dllexport) size_t wcslen(const roket_wchar_t *s) {
    size_t n = 0;
    while (s[n] != 0) n++;
    return n;
}

__declspec(dllexport) roket_wchar_t *wcscpy(roket_wchar_t *dst, const roket_wchar_t *src) {
    size_t i = 0;
    while ((dst[i] = src[i]) != 0) i++;
    return dst;
}

__declspec(dllexport) roket_wchar_t *wcsncpy(roket_wchar_t *dst, const roket_wchar_t *src, size_t n) {
    size_t i = 0;
    while (i < n && src[i] != 0) {
        dst[i] = src[i];
        i++;
    }
    while (i < n) dst[i++] = 0;
    return dst;
}

__declspec(dllexport) roket_wchar_t *wcscat(roket_wchar_t *dst, const roket_wchar_t *src) {
    size_t dlen = wcslen(dst);
    wcscpy(dst + dlen, src);
    return dst;
}

__declspec(dllexport) int wcscmp(const roket_wchar_t *a, const roket_wchar_t *b) {
    size_t i = 0;
    while (a[i] != 0 && a[i] == b[i]) i++;
    return (int)a[i] - (int)b[i];
}

__declspec(dllexport) int wcsncmp(const roket_wchar_t *a, const roket_wchar_t *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        if (a[i] != b[i] || a[i] == 0) {
            return (int)a[i] - (int)b[i];
        }
    }
    return 0;
}

__declspec(dllexport) int _wcsicmp(const roket_wchar_t *a, const roket_wchar_t *b) {
    size_t i = 0;
    for (;; i++) {
        roket_wchar_t ca = a[i];
        roket_wchar_t cb = b[i];
        if (ca >= 'A' && ca <= 'Z') ca = (roket_wchar_t)(ca + 32);
        if (cb >= 'A' && cb <= 'Z') cb = (roket_wchar_t)(cb + 32);
        if (ca != cb || ca == 0) return (int)ca - (int)cb;
    }
}

__declspec(dllexport) roket_wchar_t *wcschr(const roket_wchar_t *s, roket_wchar_t c) {
    while (*s != 0) {
        if (*s == c) return (roket_wchar_t *)s;
        s++;
    }
    return (c == 0) ? (roket_wchar_t *)s : NULL;
}

__declspec(dllexport) roket_wchar_t *wcsrchr(const roket_wchar_t *s, roket_wchar_t c) {
    const roket_wchar_t *last = NULL;
    while (*s != 0) {
        if (*s == c) last = s;
        s++;
    }
    return (c == 0) ? (roket_wchar_t *)s : (roket_wchar_t *)last;
}

__declspec(dllexport) roket_wchar_t *wcsstr(const roket_wchar_t *hay, const roket_wchar_t *needle) {
    size_t nlen = wcslen(needle);
    if (nlen == 0) return (roket_wchar_t *)hay;
    for (size_t i = 0; hay[i] != 0; i++) {
        if (wcsncmp(hay + i, needle, nlen) == 0) return (roket_wchar_t *)(hay + i);
    }
    return NULL;
}

/* ---------- 16-Byte-Aligned Heap (malloc / calloc / realloc / free) ---------- */

#define MALLOC_HDR_MAGIC 0x524B544D414C4C43ULL

typedef struct {
    uint64_t size;
    uint64_t magic;
} MallocHdr;

__declspec(dllexport) void *malloc(size_t size) {
    size_t eff = (size == 0) ? 1 : size;
    uint8_t *raw = (uint8_t *)HeapAlloc(GetProcessHeap(), 0, sizeof(MallocHdr) + eff);
    if (!raw) return NULL;
    MallocHdr *hdr = (MallocHdr *)raw;
    hdr->size = eff;
    hdr->magic = MALLOC_HDR_MAGIC;
    return raw + sizeof(MallocHdr);
}

__declspec(dllexport) void *calloc(size_t nmemb, size_t size) {
    if (nmemb != 0 && size > ((size_t)-1) / nmemb) return NULL;
    size_t total = nmemb * size;
    size_t eff = (total == 0) ? 1 : total;
    uint8_t *raw = (uint8_t *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(MallocHdr) + eff);
    if (!raw) return NULL;
    MallocHdr *hdr = (MallocHdr *)raw;
    hdr->size = eff;
    hdr->magic = MALLOC_HDR_MAGIC;
    return raw + sizeof(MallocHdr);
}

__declspec(dllexport) void free(void *ptr) {
    if (!ptr) return;
    MallocHdr *hdr = ((MallocHdr *)ptr) - 1;
    if (hdr->magic == MALLOC_HDR_MAGIC) {
        hdr->magic = 0;
        HeapFree(GetProcessHeap(), 0, hdr);
    }
}

__declspec(dllexport) void *realloc(void *ptr, size_t new_size) {
    if (!ptr) return malloc(new_size);
    if (new_size == 0) {
        free(ptr);
        return NULL;
    }
    MallocHdr *hdr = ((MallocHdr *)ptr) - 1;
    if (hdr->magic != MALLOC_HDR_MAGIC) return NULL;
    void *next = malloc(new_size);
    if (!next) return NULL;
    size_t copy_n = (hdr->size < new_size) ? (size_t)hdr->size : new_size;
    memcpy(next, ptr, copy_n);
    free(ptr);
    return next;
}

/* ---------- Stdio FILE Streams & Formatting ---------- */

typedef struct {
    HANDLE   handle;
    uint32_t flags; /* 1=in_use, 2=std_stream, 4=eof, 8=err */
    uint32_t _pad;
    uint64_t _reserved[4]; /* >= 48 bytes matching Win64 FILE stride */
} RoketFile;

#define MAX_CRT_FILES 19
static RoketFile g_iob[MAX_CRT_FILES];
static int g_iob_ready = 0;

static void ensure_iob(void) {
    if (g_iob_ready) return;
    g_iob[0].handle = GetStdHandle(STD_INPUT_HANDLE);
    g_iob[0].flags  = 3;
    g_iob[1].handle = GetStdHandle(STD_OUTPUT_HANDLE);
    g_iob[1].flags  = 3;
    g_iob[2].handle = GetStdHandle(STD_ERROR_HANDLE);
    g_iob[2].flags  = 3;
    g_iob_ready = 1;
}

__declspec(dllexport) void *__acrt_iob_func(unsigned idx) {
    ensure_iob();
    if (idx >= MAX_CRT_FILES) return NULL;
    return &g_iob[idx];
}

__declspec(dllexport) int setvbuf(void *stream, char *buf, int mode, size_t size) {
    (void)stream; (void)buf; (void)mode; (void)size;
    return 0;
}

__declspec(dllexport) int fflush(void *stream) {
    (void)stream;
    return 0;
}

__declspec(dllexport) void *fopen(const char *path, const char *mode) {
    if (!path || !mode) return NULL;
    ensure_iob();
    int slot = -1;
    for (int i = 3; i < MAX_CRT_FILES; i++) {
        if (g_iob[i].flags == 0) { slot = i; break; }
    }
    if (slot < 0) return NULL;

    DWORD access = 0;
    DWORD disp = OPEN_EXISTING;
    int append = 0;
    int plus = (strchr(mode, '+') != NULL);
    if (mode[0] == 'r') {
        access = GENERIC_READ | (plus ? GENERIC_WRITE : 0);
        disp = OPEN_EXISTING;
    } else if (mode[0] == 'w') {
        access = GENERIC_WRITE | (plus ? GENERIC_READ : 0);
        disp = CREATE_ALWAYS;
    } else if (mode[0] == 'a') {
        access = GENERIC_WRITE | (plus ? GENERIC_READ : 0);
        disp = OPEN_ALWAYS;
        append = 1;
    } else {
        return NULL;
    }

    HANDLE h = CreateFileA(path, access, 0, NULL, disp, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return NULL;
    if (append) {
        SetFilePointer(h, 0, NULL, 2 /* FILE_END */);
    }
    g_iob[slot].handle = h;
    g_iob[slot].flags = 1;
    return &g_iob[slot];
}

__declspec(dllexport) size_t fread(void *ptr, size_t size, size_t nmemb, void *stream) {
    if (!ptr || !stream || size == 0 || nmemb == 0) return 0;
    RoketFile *f = (RoketFile *)stream;
    size_t want = size * nmemb;
    DWORD got = 0;
    if (!ReadFile(f->handle, ptr, (DWORD)want, &got, NULL) || got == 0) {
        f->flags |= 4;
        return 0;
    }
    return (size_t)got / size;
}

__declspec(dllexport) size_t fwrite(const void *ptr, size_t size, size_t nmemb, void *stream) {
    if (!ptr || !stream || size == 0 || nmemb == 0) return 0;
    RoketFile *f = (RoketFile *)stream;
    size_t want = size * nmemb;
    DWORD put = 0;
    if (!WriteFile(f->handle, ptr, (DWORD)want, &put, NULL)) {
        f->flags |= 8;
        return 0;
    }
    return (size_t)put / size;
}

__declspec(dllexport) int fseek(void *stream, long offset, int whence) {
    if (!stream) return -1;
    RoketFile *f = (RoketFile *)stream;
    DWORD res = SetFilePointer(f->handle, (int32_t)offset, NULL, (DWORD)whence);
    if (res == 0xFFFFFFFFU) return -1;
    f->flags &= ~4U;
    return 0;
}

__declspec(dllexport) long ftell(void *stream) {
    if (!stream) return -1;
    RoketFile *f = (RoketFile *)stream;
    DWORD res = SetFilePointer(f->handle, 0, NULL, 1 /* FILE_CURRENT */);
    return (res == 0xFFFFFFFFU) ? -1L : (long)res;
}

__declspec(dllexport) int fclose(void *stream) {
    if (!stream) return -1;
    RoketFile *f = (RoketFile *)stream;
    if ((f->flags & 2) == 0 && (f->flags & 1) != 0) {
        CloseHandle(f->handle);
        f->handle = INVALID_HANDLE_VALUE;
        f->flags = 0;
    }
    return 0;
}

static void fmt_emit(char *dst, size_t cap, size_t *pos, char ch) {
    if (dst && *pos + 1 < cap) {
        dst[*pos] = ch;
    }
    (*pos)++;
}

static void fmt_uint(char *dst, size_t cap, size_t *pos, uint64_t val, unsigned base, int upper, int width, char pad) {
    char tmp[32];
    int n = 0;
    const char *digits = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    if (val == 0) {
        tmp[n++] = '0';
    } else {
        while (val > 0 && n < 31) {
            tmp[n++] = digits[val % base];
            val /= base;
        }
    }
    while (n < width) {
        fmt_emit(dst, cap, pos, pad);
        width--;
    }
    while (n > 0) {
        fmt_emit(dst, cap, pos, tmp[--n]);
    }
}

static int core_vsnprintf(char *buf, size_t cap, const char *fmt, va_list ap) {
    if (!fmt) return -1;
    size_t pos = 0;
    for (size_t i = 0; fmt[i] != '\0'; i++) {
        if (fmt[i] != '%') {
            fmt_emit(buf, cap, &pos, fmt[i]);
            continue;
        }
        i++;
        char pad = ' ';
        if (fmt[i] == '0') {
            pad = '0';
            i++;
        }
        int width = 0;
        while (fmt[i] >= '0' && fmt[i] <= '9') {
            width = width * 10 + (fmt[i] - '0');
            i++;
        }
        int is_long = 0;
        while (fmt[i] == 'l' || fmt[i] == 'z' || fmt[i] == 'I') {
            is_long++;
            if (fmt[i] == 'I' && fmt[i + 1] == '6' && fmt[i + 2] == '4') i += 2;
            i++;
        }
        char sp = fmt[i];
        if (sp == '\0') break;
        if (sp == '%') {
            fmt_emit(buf, cap, &pos, '%');
        } else if (sp == 'c') {
            int ch = va_arg(ap, int);
            fmt_emit(buf, cap, &pos, (char)ch);
        } else if (sp == 's') {
            const char *s = va_arg(ap, const char *);
            if (!s) s = "(null)";
            int slen = (int)strlen(s);
            while (slen < width) { fmt_emit(buf, cap, &pos, ' '); width--; }
            for (size_t k = 0; s[k] != '\0'; k++) fmt_emit(buf, cap, &pos, s[k]);
        } else if (sp == 'd' || sp == 'i') {
            int64_t v = (is_long >= 2) ? va_arg(ap, int64_t) : (int64_t)va_arg(ap, int);
            uint64_t mag = (v < 0) ? (uint64_t)(-(v + 1)) + 1ULL : (uint64_t)v;
            if (v < 0) {
                fmt_emit(buf, cap, &pos, '-');
                if (width > 0) width--;
            }
            fmt_uint(buf, cap, &pos, mag, 10, 0, width, pad);
        } else if (sp == 'u') {
            uint64_t v = (is_long >= 2) ? va_arg(ap, uint64_t) : (uint64_t)va_arg(ap, unsigned int);
            fmt_uint(buf, cap, &pos, v, 10, 0, width, pad);
        } else if (sp == 'x' || sp == 'X') {
            uint64_t v = (is_long >= 2) ? va_arg(ap, uint64_t) : (uint64_t)va_arg(ap, unsigned int);
            fmt_uint(buf, cap, &pos, v, 16, sp == 'X', width, pad);
        } else if (sp == 'p') {
            uint64_t v = (uint64_t)(uintptr_t)va_arg(ap, void *);
            fmt_emit(buf, cap, &pos, '0');
            fmt_emit(buf, cap, &pos, 'x');
            fmt_uint(buf, cap, &pos, v, 16, 0, 1, '0');
        } else {
            fmt_emit(buf, cap, &pos, sp);
        }
    }
    if (buf && cap > 0) {
        size_t term = (pos < cap) ? pos : (cap - 1);
        buf[term] = '\0';
    }
    return (int)pos;
}

__declspec(dllexport) int __stdio_common_vsprintf(
    uint64_t options,
    char *buffer,
    size_t buffer_count,
    const char *format,
    void *locale,
    va_list arglist
) {
    (void)options;
    (void)locale;
    return core_vsnprintf(buffer, buffer_count, format, arglist);
}

__declspec(dllexport) int __stdio_common_vfprintf(
    uint64_t options,
    void *stream,
    const char *format,
    void *locale,
    va_list arglist
) {
    (void)options;
    (void)locale;
    ensure_iob();
    char stack_buf[1024];
    int n = core_vsnprintf(stack_buf, sizeof(stack_buf), format, arglist);
    if (n <= 0) return n;
    size_t to_write = ((size_t)n < sizeof(stack_buf) - 1) ? (size_t)n : (sizeof(stack_buf) - 1);
    RoketFile *f = stream ? (RoketFile *)stream : &g_iob[1];
    DWORD put = 0;
    WriteFile(f->handle, stack_buf, (DWORD)to_write, &put, NULL);
    return (int)put;
}

__declspec(dllexport) int vsnprintf(char *buf, size_t n, const char *fmt, va_list ap) {
    return core_vsnprintf(buf, n, fmt, ap);
}

__declspec(dllexport) int snprintf(char *buf, size_t n, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = core_vsnprintf(buf, n, fmt, ap);
    va_end(ap);
    return r;
}

__declspec(dllexport) int sprintf(char *buf, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = core_vsnprintf(buf, (size_t)-1, fmt, ap);
    va_end(ap);
    return r;
}

__declspec(dllexport) int printf(const char *fmt, ...) {
    ensure_iob();
    va_list ap;
    va_start(ap, fmt);
    int r = __stdio_common_vfprintf(0, &g_iob[1], fmt, NULL, ap);
    va_end(ap);
    return r;
}

__declspec(dllexport) int fprintf(void *stream, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = __stdio_common_vfprintf(0, stream, fmt, NULL, ap);
    va_end(ap);
    return r;
}

__declspec(dllexport) int puts(const char *s) {
    ensure_iob();
    if (!s) s = "(null)";
    size_t len = strlen(s);
    DWORD put = 0;
    if (len > 0) WriteFile(g_iob[1].handle, s, (DWORD)len, &put, NULL);
    WriteFile(g_iob[1].handle, "\n", 1, &put, NULL);
    return (int)(len + 1);
}

__declspec(dllexport) int fputs(const char *s, void *stream) {
    if (!s || !stream) return -1;
    RoketFile *f = (RoketFile *)stream;
    DWORD put = 0;
    size_t len = strlen(s);
    if (!WriteFile(f->handle, s, (DWORD)len, &put, NULL)) return -1;
    return (int)put;
}

__declspec(dllexport) int putchar(int ch) {
    ensure_iob();
    char c = (char)ch;
    DWORD put = 0;
    WriteFile(g_iob[1].handle, &c, 1, &put, NULL);
    return (uint8_t)c;
}

/* ---------- UCRT / MSVCRT Startup, argv, Environment & Exit ---------- */

typedef void (*_PVFV)(void);
typedef int  (*_PIFV)(void);

static int   g_argc = 0;
static char *g_argv_ptrs[17];
static char  g_cmd_narrow[512];
static char *g_empty_env[1] = { NULL };
static char **g_environ_ptr = g_empty_env;
static int   g_commode = 0;
static int   g_fmode = 0;
static int   g_new_mode = 0;
static _PVFV g_atexit_fns[16];
static int   g_atexit_count = 0;

__declspec(dllexport) int _initialize_narrow_environment(void) {
    return 0;
}

__declspec(dllexport) int _configure_narrow_argv(int mode) {
    (void)mode;
    if (g_argc > 0) return 0;
    LPCWSTR wcmd = GetCommandLineW();
    size_t len = 0;
    if (wcmd) {
        while (wcmd[len] != 0 && len + 1 < sizeof(g_cmd_narrow)) {
            g_cmd_narrow[len] = (char)(wcmd[len] & 0xFF);
            len++;
        }
    }
    g_cmd_narrow[len] = '\0';

    size_t i = 0;
    while (i < len && g_argc < 16) {
        while (i < len && (g_cmd_narrow[i] == ' ' || g_cmd_narrow[i] == '\t')) i++;
        if (i >= len) break;
        if (g_cmd_narrow[i] == '"') {
            i++;
            g_argv_ptrs[g_argc++] = &g_cmd_narrow[i];
            while (i < len && g_cmd_narrow[i] != '"') i++;
            if (i < len) g_cmd_narrow[i++] = '\0';
        } else {
            g_argv_ptrs[g_argc++] = &g_cmd_narrow[i];
            while (i < len && g_cmd_narrow[i] != ' ' && g_cmd_narrow[i] != '\t') i++;
            if (i < len) g_cmd_narrow[i++] = '\0';
        }
    }
    if (g_argc == 0) {
        strcpy(g_cmd_narrow, "app.exe");
        g_argv_ptrs[0] = g_cmd_narrow;
        g_argc = 1;
    }
    g_argv_ptrs[g_argc] = NULL;
    return 0;
}

__declspec(dllexport) int *__p___argc(void) {
    if (g_argc == 0) _configure_narrow_argv(1);
    return &g_argc;
}

__declspec(dllexport) char ***__p___argv(void) {
    if (g_argc == 0) _configure_narrow_argv(1);
    static char **argv_base = g_argv_ptrs;
    return &argv_base;
}

__declspec(dllexport) char ***__p__environ(void) {
    return &g_environ_ptr;
}

__declspec(dllexport) int *__p__commode(void) { return &g_commode; }
__declspec(dllexport) int *__p__fmode(void)   { return &g_fmode; }

__declspec(dllexport) void _set_app_type(int t) { (void)t; }
__declspec(dllexport) void __set_app_type(int t) { (void)t; }
__declspec(dllexport) int _set_new_mode(int m) { int old = g_new_mode; g_new_mode = m; return old; }
__declspec(dllexport) int _configthreadlocale(int f) { (void)f; return 0; }
__declspec(dllexport) void __setusermatherr(void *fn) { (void)fn; }
__declspec(dllexport) void _fpreset(void) {}
__declspec(dllexport) void *_set_invalid_parameter_handler(void *fn) { (void)fn; return NULL; }
__declspec(dllexport) void *signal(int sig, void *fn) { (void)sig; (void)fn; return NULL; }
__declspec(dllexport) int __C_specific_handler(void) { return 0; }

__declspec(dllexport) void _initterm(_PVFV *first, _PVFV *last) {
    for (_PVFV *p = first; p < last; p++) {
        if (*p) (*p)();
    }
}

__declspec(dllexport) int _initterm_e(_PIFV *first, _PIFV *last) {
    for (_PIFV *p = first; p < last; p++) {
        if (*p) {
            int rc = (*p)();
            if (rc != 0) return rc;
        }
    }
    return 0;
}

__declspec(dllexport) int _crt_atexit(_PVFV fn) {
    if (fn && g_atexit_count < 16) {
        g_atexit_fns[g_atexit_count++] = fn;
    }
    return 0;
}

__declspec(dllexport) int atexit(_PVFV fn) {
    return _crt_atexit(fn);
}

__declspec(dllexport) void _cexit(void) {
    while (g_atexit_count > 0) {
        _PVFV fn = g_atexit_fns[--g_atexit_count];
        if (fn) fn();
    }
}

__declspec(dllexport) __attribute__((noreturn)) void _exit(int status) {
    ExitProcess((uint32_t)status);
}

__declspec(dllexport) __attribute__((noreturn)) void exit(int status) {
    _cexit();
    ExitProcess((uint32_t)status);
}

__declspec(dllexport) __attribute__((noreturn)) void abort(void) {
    ExitProcess(134);
}

/* ---------- Phase 3 UCRT Extensions (docs/specs/windows-ucrt-and-apisets.md) ---------- */

static int g_crt_errno = 0;
static char g_getenv_buf[260];

__declspec(dllexport) int *_errno(void) {
    return &g_crt_errno;
}

__declspec(dllexport) void *memchr(const void *s, int c, size_t n) {
    const uint8_t *p = (const uint8_t *)s;
    uint8_t want = (uint8_t)c;
    for (size_t i = 0; i < n; i++) {
        if (p[i] == want) return (void *)(p + i);
    }
    return NULL;
}

__declspec(dllexport) size_t strnlen(const char *s, size_t maxlen) {
    size_t n = 0;
    while (n < maxlen && s[n]) n++;
    return n;
}

__declspec(dllexport) int tolower(int c) {
    return (c >= 'A' && c <= 'Z') ? (c + ('a' - 'A')) : c;
}

__declspec(dllexport) int toupper(int c) {
    return (c >= 'a' && c <= 'z') ? (c - ('a' - 'A')) : c;
}

__declspec(dllexport) int isdigit(int c) {
    return (c >= '0' && c <= '9');
}

__declspec(dllexport) int isspace(int c) {
    return (c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f');
}

__declspec(dllexport) int isalpha(int c) {
    return ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'));
}

__declspec(dllexport) int isalnum(int c) {
    return isalpha(c) || isdigit(c);
}

__declspec(dllexport) int isxdigit(int c) {
    return isdigit(c) || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

__declspec(dllexport) int _stricmp(const char *a, const char *b) {
    while (*a && *b) {
        int ca = tolower((unsigned char)*a);
        int cb = tolower((unsigned char)*b);
        if (ca != cb) return ca - cb;
        a++;
        b++;
    }
    return tolower((unsigned char)*a) - tolower((unsigned char)*b);
}

__declspec(dllexport) int _strnicmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        int ca = tolower((unsigned char)a[i]);
        int cb = tolower((unsigned char)b[i]);
        if (ca != cb) return ca - cb;
        if (ca == 0) return 0;
    }
    return 0;
}

__declspec(dllexport) char *_strdup(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s) + 1;
    char *copy = (char *)malloc(n);
    if (!copy) return NULL;
    memcpy(copy, s, n);
    return copy;
}

__declspec(dllexport) char *strdup(const char *s) {
    return _strdup(s);
}

static int digit_val(int c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'z') return c - 'a' + 10;
    if (c >= 'A' && c <= 'Z') return c - 'A' + 10;
    return -1;
}

__declspec(dllexport) unsigned long long strtoull(const char *s, char **endptr, int base) {
    const char *p = s;
    while (isspace((unsigned char)*p)) p++;
    int neg = 0;
    if (*p == '+') p++;
    else if (*p == '-') { neg = 1; p++; }

    if (base == 0) {
        if (p[0] == '0' && (p[1] == 'x' || p[1] == 'X')) { base = 16; p += 2; }
        else if (p[0] == '0') { base = 8; p += 1; }
        else { base = 10; }
    } else if (base == 16 && p[0] == '0' && (p[1] == 'x' || p[1] == 'X')) {
        p += 2;
    }

    unsigned long long acc = 0;
    int any = 0;
    while (*p) {
        int d = digit_val((unsigned char)*p);
        if (d < 0 || d >= base) break;
        acc = acc * (unsigned long long)base + (unsigned long long)d;
        any = 1;
        p++;
    }
    if (endptr) *endptr = (char *)(any ? p : s);
    return neg ? (0ULL - acc) : acc;
}

__declspec(dllexport) long long strtoll(const char *s, char **endptr, int base) {
    return (long long)strtoull(s, endptr, base);
}

__declspec(dllexport) unsigned long strtoul(const char *s, char **endptr, int base) {
    return (unsigned long)strtoull(s, endptr, base);
}

__declspec(dllexport) long strtol(const char *s, char **endptr, int base) {
    return (long)strtoull(s, endptr, base);
}

static void swap_bytes(uint8_t *a, uint8_t *b, size_t size) {
    uint8_t tmp[64];
    size_t off = 0;
    while (off < size) {
        size_t chunk = (size - off) < sizeof(tmp) ? (size - off) : sizeof(tmp);
        memcpy(tmp, a + off, chunk);
        memcpy(a + off, b + off, chunk);
        memcpy(b + off, tmp, chunk);
        off += chunk;
    }
}

/* Iterative shell sort: zero recursion depth, safe on minimal stacks. */
__declspec(dllexport) void qsort(void *base, size_t nmemb, size_t size,
                                 int (*compar)(const void *, const void *)) {
    if (!base || !compar || nmemb < 2 || size == 0) return;
    uint8_t *b = (uint8_t *)base;
    for (size_t gap = nmemb / 2; gap > 0; gap /= 2) {
        for (size_t i = gap; i < nmemb; i++) {
            size_t j = i;
            while (j >= gap && compar(b + (j - gap) * size, b + j * size) > 0) {
                swap_bytes(b + (j - gap) * size, b + j * size, size);
                j -= gap;
            }
        }
    }
}

__declspec(dllexport) void *bsearch(const void *key, const void *base, size_t nmemb,
                                   size_t size, int (*compar)(const void *, const void *)) {
    if (!key || !base || !compar || size == 0) return NULL;
    const uint8_t *b = (const uint8_t *)base;
    size_t lo = 0, hi = nmemb;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        const void *elem = b + mid * size;
        int cmp = compar(key, elem);
        if (cmp == 0) return (void *)elem;
        if (cmp < 0) hi = mid;
        else lo = mid + 1;
    }
    return NULL;
}

__declspec(dllexport) int fgetc(void *stream) {
    unsigned char ch = 0;
    if (fread(&ch, 1, 1, stream) != 1) return -1;
    return (int)ch;
}

__declspec(dllexport) char *fgets(char *s, int size, void *stream) {
    if (!s || size <= 0 || !stream) return NULL;
    int i = 0;
    while (i + 1 < size) {
        int ch = fgetc(stream);
        if (ch < 0) {
            if (i == 0) return NULL;
            break;
        }
        s[i++] = (char)ch;
        if (ch == '\n') break;
    }
    s[i] = '\0';
    return s;
}

__declspec(dllexport) int fputc(int c, void *stream) {
    unsigned char ch = (unsigned char)c;
    if (fwrite(&ch, 1, 1, stream) != 1) return -1;
    return (int)ch;
}

__declspec(dllexport) int feof(void *stream) {
    (void)stream;
    return 0;
}

__declspec(dllexport) int ferror(void *stream) {
    (void)stream;
    return 0;
}

__declspec(dllexport) void clearerr(void *stream) {
    (void)stream;
}

__declspec(dllexport) int remove(const char *path) {
    return DeleteFileA(path) ? 0 : -1;
}

__declspec(dllexport) int rename(const char *oldpath, const char *newpath) {
    return MoveFileA(oldpath, newpath) ? 0 : -1;
}

__declspec(dllexport) char *getenv(const char *name) {
    if (!name || !name[0]) return NULL;
    DWORD n = GetEnvironmentVariableA(name, g_getenv_buf, sizeof(g_getenv_buf));
    if (n == 0 || n >= sizeof(g_getenv_buf)) return NULL;
    return g_getenv_buf;
}

__declspec(dllexport) uintptr_t _beginthreadex(
    void *security,
    unsigned stack_size,
    unsigned (__stdcall *start_address)(void *),
    void *arglist,
    unsigned initflag,
    unsigned *thrdaddr
) {
    DWORD tid = 0;
    HANDLE h = CreateThread(
        security,
        (size_t)stack_size,
        (uint32_t (*)(void *))(void *)start_address,
        arglist,
        (DWORD)initflag,
        &tid
    );
    if (thrdaddr) *thrdaddr = (unsigned)tid;
    return (uintptr_t)h;
}

__declspec(dllexport) __attribute__((noreturn)) void _endthreadex(unsigned retval) {
    ExitThread((uint32_t)retval);
}

__declspec(dllexport) int64_t _time64(int64_t *tloc) {
    int64_t secs = (int64_t)(GetTickCount64() / 1000ULL);
    if (tloc) *tloc = secs;
    return secs;
}

__declspec(dllexport) int64_t time(int64_t *tloc) {
    return _time64(tloc);
}

__declspec(dllexport) long clock(void) {
    return (long)GetTickCount64();
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
