#include <stdint.h>
#include <stddef.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef uint16_t WCHAR;
typedef void    *HANDLE;
typedef void    *LPVOID;

#define INVALID_FILE_ATTRIBUTES 0xFFFFFFFFU
#define FILE_ATTRIBUTE_DIRECTORY 0x10U

__declspec(dllimport) DWORD GetFileAttributesA(const char *path);
__declspec(dllimport) DWORD GetFileAttributesW(const WCHAR *path);

static int to_lower_ascii(int c) {
    return (c >= 'A' && c <= 'Z') ? (c + ('a' - 'A')) : c;
}

__declspec(dllexport) BOOL PathFileExistsA(const char *path) {
    if (!path || !path[0]) return 0;
    return GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES;
}

__declspec(dllexport) BOOL PathFileExistsW(const WCHAR *path) {
    if (!path || !path[0]) return 0;
    return GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES;
}

__declspec(dllexport) BOOL PathIsDirectoryA(const char *path) {
    if (!path || !path[0]) return 0;
    DWORD attr = GetFileAttributesA(path);
    return (attr != INVALID_FILE_ATTRIBUTES) && ((attr & FILE_ATTRIBUTE_DIRECTORY) != 0);
}

__declspec(dllexport) BOOL PathIsDirectoryW(const WCHAR *path) {
    if (!path || !path[0]) return 0;
    DWORD attr = GetFileAttributesW(path);
    return (attr != INVALID_FILE_ATTRIBUTES) && ((attr & FILE_ATTRIBUTE_DIRECTORY) != 0);
}

__declspec(dllexport) const char *PathFindFileNameA(const char *path) {
    if (!path) return NULL;
    const char *last = path;
    for (const char *p = path; *p; p++) {
        if (*p == '\\' || *p == '/') last = p + 1;
    }
    return last;
}

__declspec(dllexport) const WCHAR *PathFindFileNameW(const WCHAR *path) {
    if (!path) return NULL;
    const WCHAR *last = path;
    for (const WCHAR *p = path; *p; p++) {
        if (*p == '\\' || *p == '/') last = p + 1;
    }
    return last;
}

__declspec(dllexport) const char *PathFindExtensionA(const char *path) {
    if (!path) return NULL;
    const char *file = PathFindFileNameA(path);
    const char *dot = NULL;
    const char *p = file;
    while (*p) {
        if (*p == '.') dot = p;
        p++;
    }
    return dot ? dot : p;
}

__declspec(dllexport) const WCHAR *PathFindExtensionW(const WCHAR *path) {
    if (!path) return NULL;
    const WCHAR *file = PathFindFileNameW(path);
    const WCHAR *dot = NULL;
    const WCHAR *p = file;
    while (*p) {
        if (*p == '.') dot = p;
        p++;
    }
    return dot ? dot : p;
}

__declspec(dllexport) BOOL PathRemoveFileSpecA(char *path) {
    if (!path) return 0;
    char *last = NULL;
    for (char *p = path; *p; p++) {
        if (*p == '\\' || *p == '/') last = p;
    }
    if (!last) return 0;
    if (last > path && last[-1] == ':') last[1] = '\0';
    else *last = '\0';
    return 1;
}

__declspec(dllexport) BOOL PathRemoveFileSpecW(WCHAR *path) {
    if (!path) return 0;
    WCHAR *last = NULL;
    for (WCHAR *p = path; *p; p++) {
        if (*p == '\\' || *p == '/') last = p;
    }
    if (!last) return 0;
    if (last > path && last[-1] == ':') last[1] = 0;
    else *last = 0;
    return 1;
}

__declspec(dllexport) char *PathCombineA(char *dest, const char *dir, const char *file) {
    if (!dest) return NULL;
    size_t i = 0;
    if (dir) {
        while (dir[i] && i + 1 < 260) { dest[i] = dir[i]; i++; }
        if (i > 0 && dest[i - 1] != '\\' && dest[i - 1] != '/' && i + 1 < 260) {
            dest[i++] = '\\';
        }
    }
    if (file) {
        for (size_t j = 0; file[j] && i + 1 < 260; j++) dest[i++] = file[j];
    }
    dest[i] = '\0';
    return dest;
}

__declspec(dllexport) WCHAR *PathCombineW(WCHAR *dest, const WCHAR *dir, const WCHAR *file) {
    if (!dest) return NULL;
    size_t i = 0;
    if (dir) {
        while (dir[i] && i + 1 < 260) { dest[i] = dir[i]; i++; }
        if (i > 0 && dest[i - 1] != '\\' && dest[i - 1] != '/' && i + 1 < 260) {
            dest[i++] = '\\';
        }
    }
    if (file) {
        for (size_t j = 0; file[j] && i + 1 < 260; j++) dest[i++] = file[j];
    }
    dest[i] = 0;
    return dest;
}

__declspec(dllexport) BOOL PathAppendA(char *path, const char *more) {
    if (!path || !more) return 0;
    size_t i = 0;
    while (path[i] && i + 1 < 260) i++;
    if (i > 0 && path[i - 1] != '\\' && path[i - 1] != '/' && i + 1 < 260) {
        path[i++] = '\\';
    }
    for (size_t j = 0; more[j] && i + 1 < 260; j++) path[i++] = more[j];
    path[i] = '\0';
    return 1;
}

__declspec(dllexport) BOOL PathAppendW(WCHAR *path, const WCHAR *more) {
    if (!path || !more) return 0;
    size_t i = 0;
    while (path[i] && i + 1 < 260) i++;
    if (i > 0 && path[i - 1] != '\\' && path[i - 1] != '/' && i + 1 < 260) {
        path[i++] = '\\';
    }
    for (size_t j = 0; more[j] && i + 1 < 260; j++) path[i++] = more[j];
    path[i] = 0;
    return 1;
}

__declspec(dllexport) int StrCmpICA(const char *a, const char *b) {
    if (!a || !b) return 0;
    while (*a && *b) {
        int ca = to_lower_ascii((unsigned char)*a);
        int cb = to_lower_ascii((unsigned char)*b);
        if (ca != cb) return ca - cb;
        a++;
        b++;
    }
    return to_lower_ascii((unsigned char)*a) - to_lower_ascii((unsigned char)*b);
}

__declspec(dllexport) const char *StrStrIA(const char *hay, const char *needle) {
    if (!hay || !needle) return NULL;
    if (!needle[0]) return hay;
    for (const char *h = hay; *h; h++) {
        size_t i = 0;
        while (needle[i] && h[i] &&
               to_lower_ascii((unsigned char)h[i]) == to_lower_ascii((unsigned char)needle[i])) {
            i++;
        }
        if (!needle[i]) return h;
    }
    return NULL;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
