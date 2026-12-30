#include <stdint.h>

typedef uint32_t DWORD;
typedef int32_t  BOOL;
typedef uint16_t WCHAR;
typedef void    *HANDLE;
typedef void    *LPVOID;
typedef int32_t  GpStatus;

__declspec(dllexport) GpStatus GdiplusStartup(uintptr_t *token, const void *input, void *output) {
    (void)input; (void)output;
    if (token) *token = 1;
    return 0; /* Ok */
}

__declspec(dllexport) void GdiplusShutdown(uintptr_t token) {
    (void)token;
}

__declspec(dllexport) GpStatus GdipLoadImageFromFile(const WCHAR *filename, void **image) {
    (void)filename;
    if (image) *image = NULL;
    return 2; /* InvalidParameter */
}

__declspec(dllexport) GpStatus GdipSaveImageToFile(void *image, const WCHAR *filename, const void *clsidEncoder, const void *encoderParams) {
    (void)image; (void)filename; (void)clsidEncoder; (void)encoderParams;
    return 1; /* GenericError */
}

__declspec(dllexport) GpStatus GdipDisposeImage(void *image) {
    (void)image;
    return 0;
}

BOOL __stdcall DllMain(HANDLE hInst, DWORD reason, LPVOID reserved) {
    (void)hInst; (void)reason; (void)reserved;
    return 1;
}
