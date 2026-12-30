#include <stdint.h>

typedef void *HWND;
typedef void *HDC;
typedef void *HBRUSH;
typedef void *HGDIOBJ;
typedef void *HINSTANCE;
typedef void *HICON;
typedef void *HCURSOR;
typedef void *HMENU;
typedef void *HANDLE;
typedef uint32_t COLORREF;
typedef uint16_t ATOM;
typedef int64_t LRESULT;
typedef LRESULT (*WNDPROC)(HWND, uint32_t, uint64_t, int64_t);

typedef struct {
    int32_t x;
    int32_t y;
} POINT;

typedef struct {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
} RECT;

typedef struct {
    uint32_t cbSize;
    uint32_t style;
    WNDPROC  lpfnWndProc;
    int32_t  cbClsExtra;
    int32_t  cbWndExtra;
    HINSTANCE hInstance;
    HICON    hIcon;
    HCURSOR  hCursor;
    HBRUSH   hbrBackground;
    const char *lpszMenuName;
    const char *lpszClassName;
    HICON    hIconSm;
} WNDCLASSEXA;

typedef struct {
    HWND     hwnd;
    uint32_t message;
    uint32_t _pad0;
    uint64_t wParam;
    int64_t  lParam;
    uint32_t time;
    POINT    pt;
    uint32_t _pad1;
} MSG;

typedef struct {
    HDC      hdc;
    int32_t  fErase;
    RECT     rcPaint;
    int32_t  fRestore;
    int32_t  fIncUpdate;
    uint8_t  rgbReserved[32];
    uint32_t _pad;
} PAINTSTRUCT;

#define RGB(r, g, b) ((COLORREF)(((uint32_t)(r) & 0xFF) | (((uint32_t)(g) & 0xFF) << 8) | (((uint32_t)(b) & 0xFF) << 16)))
#define TRANSPARENT 1
#define OPAQUE      2
#define CLR_INVALID ((COLORREF)0xFFFFFFFFu)

#define WS_VISIBLE  0x10000000u
#define SW_SHOW     5
#define WM_CREATE   0x0001u
#define WM_DESTROY  0x0002u
#define WM_PAINT    0x000Fu
#define WM_KEYDOWN  0x0100u
#define WM_CHAR     0x0102u
#define WM_USER     0x0400u

__declspec(dllimport) HDC GetDC(HWND hWnd);
__declspec(dllimport) int ReleaseDC(HWND hWnd, HDC hDC);
__declspec(dllimport) int FillRect(HDC hDC, const RECT *lprc, HBRUSH hbr);
__declspec(dllimport) ATOM RegisterClassExA(const WNDCLASSEXA *lpwcx);
__declspec(dllimport) HWND CreateWindowExA(uint32_t dwExStyle, const char *lpClassName, const char *lpWindowName, uint32_t dwStyle, int X, int Y, int nWidth, int nHeight, HWND hWndParent, HMENU hMenu, HINSTANCE hInstance, void *lpParam);
__declspec(dllimport) int ShowWindow(HWND hWnd, int nCmdShow);
__declspec(dllimport) int UpdateWindow(HWND hWnd);
__declspec(dllimport) int DestroyWindow(HWND hWnd);
__declspec(dllimport) int GetMessageA(MSG *lpMsg, HWND hWnd, uint32_t wMsgFilterMin, uint32_t wMsgFilterMax);
__declspec(dllimport) int PeekMessageA(MSG *lpMsg, HWND hWnd, uint32_t wMsgFilterMin, uint32_t wMsgFilterMax, uint32_t wRemoveMsg);
__declspec(dllimport) int TranslateMessage(const MSG *lpMsg);
__declspec(dllimport) LRESULT DispatchMessageA(const MSG *lpMsg);
__declspec(dllimport) int PostMessageA(HWND hWnd, uint32_t Msg, uint64_t wParam, int64_t lParam);
__declspec(dllimport) void PostQuitMessage(int nExitCode);
__declspec(dllimport) LRESULT DefWindowProcA(HWND hWnd, uint32_t Msg, uint64_t wParam, int64_t lParam);
__declspec(dllimport) HDC BeginPaint(HWND hWnd, PAINTSTRUCT *lpPaint);
__declspec(dllimport) int EndPaint(HWND hWnd, const PAINTSTRUCT *lpPaint);
__declspec(dllimport) int InvalidateRect(HWND hWnd, const RECT *lpRect, int bErase);
__declspec(dllimport) int GetClientRect(HWND hWnd, RECT *lpRect);
__declspec(dllimport) int GetCursorPos(POINT *lpPoint);

__declspec(dllimport) HBRUSH CreateSolidBrush(COLORREF color);
__declspec(dllimport) int DeleteObject(HGDIOBJ ho);
__declspec(dllimport) COLORREF SetTextColor(HDC hdc, COLORREF color);
__declspec(dllimport) COLORREF SetBkColor(HDC hdc, COLORREF color);
__declspec(dllimport) int SetBkMode(HDC hdc, int mode);
__declspec(dllimport) int TextOutA(HDC hdc, int x, int y, const char *lpString, int c);

__declspec(dllimport) HANDLE GetStdHandle(uint32_t nStdHandle);
__declspec(dllimport) uint32_t GetLastError(void);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, uint32_t nBytes, uint32_t *lpWritten, void *lpOverlapped);
__declspec(dllimport) void ExitProcess(uint32_t uExitCode);

static int fill_box(HDC hdc, int32_t l, int32_t t, int32_t r, int32_t b, COLORREF color) {
    RECT rc = { l, t, r, b };
    HBRUSH br = CreateSolidBrush(color);
    int ok = FillRect(hdc, &rc, br);
    DeleteObject(br);
    return ok;
}

static uint32_t g_seen_create = 0;
static uint32_t g_seen_paint = 0;
static uint32_t g_seen_char = 0;
static uint32_t g_seen_user = 0;
static uint32_t g_seen_destroy = 0;

static LRESULT roket_wnd_proc(HWND hwnd, uint32_t msg, uint64_t wp, int64_t lp) {
    if (msg == WM_CREATE) {
        g_seen_create++;
        return 0;
    }
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC hdc = BeginPaint(hwnd, &ps);
        if (!hdc) ExitProcess(31);
        fill_box(hdc, 10, 10, 120, 44, RGB(14, 165, 233));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, RGB(255, 255, 255));
        const char txt[] = "WndProc OK";
        if (!TextOutA(hdc, 18, 22, txt, (int)(sizeof(txt) - 1))) ExitProcess(32);
        if (!EndPaint(hwnd, &ps)) ExitProcess(33);
        g_seen_paint++;
        return 0;
    }
    if (msg == WM_CHAR) {
        if (wp != (uint64_t)'R') ExitProcess(34);
        g_seen_char++;
        return 0;
    }
    if (msg == WM_USER + 7) {
        if (wp != 0x1234u) ExitProcess(35);
        g_seen_user++;
        if (!DestroyWindow(hwnd)) ExitProcess(36);
        return 0;
    }
    if (msg == WM_DESTROY) {
        g_seen_destroy++;
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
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

    // Verify invalid SetBkMode sets ERROR_INVALID_PARAMETER (87)
    if (SetBkMode(hdc, 99) != 0 || GetLastError() != 87) ExitProcess(10);

    // Render transparent white title text over the blue title bar
    if (SetBkMode(hdc, TRANSPARENT) != OPAQUE) ExitProcess(11);
    if (SetTextColor(hdc, RGB(255, 255, 255)) == CLR_INVALID) ExitProcess(12);
    const char title[] = "roket Win32 GDI";
    if (!TextOutA(hdc, 430, 152, title, (int)(sizeof(title) - 1))) ExitProcess(13);

    // Render opaque badge text inside the client area
    if (SetBkMode(hdc, OPAQUE) != TRANSPARENT) ExitProcess(14);
    if (SetBkColor(hdc, RGB(15, 23, 42)) == CLR_INVALID) ExitProcess(15);
    if (SetTextColor(hdc, RGB(56, 189, 248)) != RGB(255, 255, 255)) ExitProcess(16);
    const char badge[] = "PE32+ TextOutA OK";
    if (!TextOutA(hdc, 452, 202, badge, (int)(sizeof(badge) - 1))) ExitProcess(17);

    ReleaseDC((HWND)0, hdc);

    // Real Win32 window class, window creation, message loop, WndProc, BeginPaint/EndPaint & cursor query
    WNDCLASSEXA wc = {0};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = roket_wnd_proc;
    wc.hbrBackground = CreateSolidBrush(RGB(242, 245, 250));
    wc.lpszClassName = "RoketWinClass";
    if (!RegisterClassExA(&wc)) ExitProcess(20);

    HWND hwnd = CreateWindowExA(
        0,
        "RoketWinClass",
        "Roket Win32 App",
        WS_VISIBLE,
        360,
        120,
        260,
        200,
        (HWND)0,
        (HMENU)0,
        (HINSTANCE)0,
        (void *)0
    );
    if (!hwnd) ExitProcess(21);
    ShowWindow(hwnd, SW_SHOW);
    if (!UpdateWindow(hwnd)) ExitProcess(22);

    RECT crc = {0};
    if (!GetClientRect(hwnd, &crc) || crc.right <= 0 || crc.bottom <= 0) ExitProcess(23);
    POINT cpt = { -1, -1 };
    if (!GetCursorPos(&cpt) || cpt.x < 0 || cpt.y < 0) ExitProcess(24);

    if (!PostMessageA(hwnd, WM_KEYDOWN, (uint64_t)'R', 0)) ExitProcess(25);
    if (!PostMessageA(hwnd, WM_USER + 7, 0x1234u, 0)) ExitProcess(26);

    MSG msg = {0};
    int gm;
    while ((gm = GetMessageA(&msg, (HWND)0, 0, 0)) > 0) {
        TranslateMessage(&msg);
        DispatchMessageA(&msg);
    }
    if (gm != 0 || msg.wParam != 0) ExitProcess(27);
    if (!g_seen_create || !g_seen_paint || !g_seen_char || !g_seen_user || !g_seen_destroy) {
        ExitProcess(28);
    }

    HANDLE stdout_h = GetStdHandle((uint32_t)-11);
    const char msg_ok[] = "[TEST:win32-gdi] PASS (user32+gdi32 WndProc+MsgLoop+BeginPaint+FillRect+TextOutA+GetCursorPos)\n";
    uint32_t written = 0;
    WriteFile(stdout_h, msg_ok, (uint32_t)(sizeof(msg_ok) - 1), &written, (void *)0);
    ExitProcess(0);
}

void _start(void) {
    win_gfx_main();
}
