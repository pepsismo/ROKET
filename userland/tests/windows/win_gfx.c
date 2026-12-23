#include <stdint.h>

typedef void *HWND;
typedef void *HDC;
typedef void *HBRUSH;
typedef void *HGDIOBJ;
typedef void *HANDLE;
typedef uint32_t COLORREF;

typedef struct {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
} RECT;

#define RGB(r, g, b) ((COLORREF)(((uint32_t)(r) & 0xFF) | (((uint32_t)(g) & 0xFF) << 8) | (((uint32_t)(b) & 0xFF) << 16)))

__declspec(dllimport) HDC GetDC(HWND hWnd);
__declspec(dllimport) int ReleaseDC(HWND hWnd, HDC hDC);
__declspec(dllimport) int FillRect(HDC hDC, const RECT *lprc, HBRUSH hbr);
__declspec(dllimport) HBRUSH CreateSolidBrush(COLORREF color);
__declspec(dllimport) int DeleteObject(HGDIOBJ ho);

__declspec(dllimport) HANDLE GetStdHandle(uint32_t nStdHandle);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, uint32_t nBytes, uint32_t *lpWritten, void *lpOverlapped);
__declspec(dllimport) void ExitProcess(uint32_t uExitCode);

static int fill_box(HDC hdc, int32_t l, int32_t t, int32_t r, int32_t b, COLORREF color) {
    RECT rc = { l, t, r, b };
    HBRUSH br = CreateSolidBrush(color);
    int ok = FillRect(hdc, &rc, br);
    DeleteObject(br);
    return ok;
}

void win_gfx_main(void) {
    HDC hdc = GetDC((HWND)0);
    if (!hdc) ExitProcess(1);

    // Draw a classic Win32-styled mini window in the bottom-right area (420..620, 140..330)
    if (!fill_box(hdc, 420, 140, 620, 330, RGB(192, 192, 192))) ExitProcess(2); // Outer frame
    if (!fill_box(hdc, 424, 144, 616, 168, RGB(0, 88, 180)))   ExitProcess(3); // Blue title bar
    if (!fill_box(hdc, 598, 148, 612, 162, RGB(220, 60, 60)))  ExitProcess(4); // Close button
    if (!fill_box(hdc, 580, 148, 594, 162, RGB(230, 180, 40))) ExitProcess(5); // Min button
    if (!fill_box(hdc, 424, 172, 616, 326, RGB(242, 245, 250))) ExitProcess(6); // Client area
    if (!fill_box(hdc, 440, 190, 600, 224, RGB(34, 197, 94)))  ExitProcess(7); // Green accent bar
    if (!fill_box(hdc, 440, 240, 515, 306, RGB(249, 115, 22))) ExitProcess(8); // Orange tile
    if (!fill_box(hdc, 525, 240, 600, 306, RGB(59, 130, 246))) ExitProcess(9); // Blue tile

    ReleaseDC((HWND)0, hdc);

    HANDLE stdout_h = GetStdHandle((uint32_t)-11);
    const char msg[] = "[TEST:win32-gdi] PASS (user32+gdi32 FillRect+CreateSolidBrush)\n";
    uint32_t written = 0;
    WriteFile(stdout_h, msg, (uint32_t)(sizeof(msg) - 1), &written, (void *)0);
    ExitProcess(0);
}

void _start(void) {
    win_gfx_main();
}
