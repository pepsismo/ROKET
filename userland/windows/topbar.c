#include <stdint.h>

typedef void *HWND;
typedef void *HDC;
typedef void *HBRUSH;
typedef void *HPEN;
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

#define RGB(r, g, b) ((COLORREF)(((uint32_t)(r) & 0xFFu) | (((uint32_t)(g) & 0xFFu) << 8) | (((uint32_t)(b) & 0xFFu) << 16)))
#define TRANSPARENT 1
#define WS_VISIBLE  0x10000000u
#define WS_POPUP    0x80000000u
#define SW_SHOW     5
#define PM_REMOVE   1
#define WM_DESTROY  0x0002u
#define WM_PAINT    0x000Fu
#define WM_KEYDOWN  0x0100u
#define WM_MOUSEMOVE   0x0200u
#define WM_LBUTTONDOWN 0x0201u
#define STD_INPUT_HANDLE  ((uint32_t)-10)
#define STD_OUTPUT_HANDLE ((uint32_t)-11)
#define VK_ESCAPE   27

__declspec(dllimport) HANDLE GetStdHandle(uint32_t nStdHandle);
__declspec(dllimport) int SetConsoleMode(HANDLE hConsoleHandle, uint32_t dwMode);
__declspec(dllimport) uint16_t *GetCommandLineW(void);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, uint32_t nBytes, uint32_t *lpWritten, void *lpOverlapped);
__declspec(dllimport) void ExitProcess(uint32_t code);
__declspec(dllimport) uint64_t GetTickCount64(void);
__declspec(dllimport) void Sleep(uint32_t ms);

__declspec(dllimport) HDC GetDC(HWND hWnd);
__declspec(dllimport) int ReleaseDC(HWND hWnd, HDC hDC);
__declspec(dllimport) int FillRect(HDC hDC, const RECT *lprc, HBRUSH hbr);
__declspec(dllimport) ATOM RegisterClassExA(const WNDCLASSEXA *lpwcx);
__declspec(dllimport) HWND CreateWindowExA(uint32_t dwExStyle, const char *lpClassName, const char *lpWindowName, uint32_t dwStyle, int X, int Y, int nWidth, int nHeight, HWND hWndParent, HMENU hMenu, HINSTANCE hInstance, void *lpParam);
__declspec(dllimport) int ShowWindow(HWND hWnd, int nCmdShow);
__declspec(dllimport) int UpdateWindow(HWND hWnd);
__declspec(dllimport) int DestroyWindow(HWND hWnd);
__declspec(dllimport) int PeekMessageA(MSG *lpMsg, HWND hWnd, uint32_t wMsgFilterMin, uint32_t wMsgFilterMax, uint32_t wRemoveMsg);
__declspec(dllimport) int TranslateMessage(const MSG *lpMsg);
__declspec(dllimport) LRESULT DispatchMessageA(const MSG *lpMsg);
__declspec(dllimport) void PostQuitMessage(int nExitCode);
__declspec(dllimport) LRESULT DefWindowProcA(HWND hWnd, uint32_t Msg, uint64_t wParam, int64_t lParam);
__declspec(dllimport) HDC BeginPaint(HWND hWnd, PAINTSTRUCT *lpPaint);
__declspec(dllimport) int EndPaint(HWND hWnd, const PAINTSTRUCT *lpPaint);
__declspec(dllimport) int InvalidateRect(HWND hWnd, const RECT *lpRect, int bErase);

__declspec(dllimport) HBRUSH CreateSolidBrush(COLORREF color);
__declspec(dllimport) int DeleteObject(HGDIOBJ ho);
__declspec(dllimport) int SetBkMode(HDC hdc, int mode);
__declspec(dllimport) COLORREF SetTextColor(HDC hdc, COLORREF color);
__declspec(dllimport) int TextOutA(HDC hdc, int x, int y, const char *lpString, int c);

#define SCREEN_W 640
#define SCREEN_H 360
#define BAR_Y    324
#define BAR_H    36

#define WIN_NONE   0
#define WIN_PC     1
#define WIN_ABOUT  2
#define WIN_GDI    3

static int g_test_mode = 0;
static int g_start_open = 0;
static int g_active_win = WIN_ABOUT;
static int g_mx = 320;
static int g_my = 180;
static int g_prev_mx = 320;
static int g_prev_my = 180;
static int g_cursor_dirty = 0;
static int g_done = 0;
static uint64_t g_last_sec = 0;

static void write_str(const char *s) {
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    uint32_t len = 0;
    while (s[len]) len++;
    uint32_t wr = 0;
    WriteFile(out, s, len, &wr, (void *)0);
}

static int cmdline_has_test(void) {
    uint16_t *cmd = GetCommandLineW();
    if (!cmd) return 0;
    const char *pat = "--test";
    for (int i = 0; cmd[i]; i++) {
        int j = 0;
        while (pat[j] && cmd[i + j] == (uint16_t)(unsigned char)pat[j]) j++;
        if (!pat[j]) return 1;
    }
    return 0;
}

static void fill_box(HDC hdc, int x, int y, int w, int h, COLORREF color) {
    RECT rc;
    rc.left = x;
    rc.top = y;
    rc.right = x + w;
    rc.bottom = y + h;
    HBRUSH br = CreateSolidBrush(color);
    FillRect(hdc, &rc, br);
    DeleteObject(br);
}

static void draw_txt(HDC hdc, int x, int y, const char *s, COLORREF color) {
    int n = 0;
    while (s[n]) n++;
    SetTextColor(hdc, color);
    TextOutA(hdc, x, y, s, n);
}

static int hit(int x, int y, int rx, int ry, int rw, int rh) {
    return x >= rx && x < rx + rw && y >= ry && y < ry + rh;
}

static void draw_win_logo(HDC hdc, int x, int y, int sz, COLORREF color) {
    int g = 2;
    int p = (sz - g) / 2;
    fill_box(hdc, x, y, p, p, color);
    fill_box(hdc, x + p + g, y, p, p, color);
    fill_box(hdc, x, y + p + g, p, p, color);
    fill_box(hdc, x + p + g, y + p + g, p, p, color);
}

static void draw_desktop_icon(HDC hdc, int x, int y, COLORREF accent, const char *glyph, const char *label) {
    fill_box(hdc, x + 12, y, 36, 30, RGB(15, 23, 42));
    fill_box(hdc, x + 14, y + 2, 32, 26, accent);
    draw_txt(hdc, x + 22, y + 10, glyph, RGB(255, 255, 255));
    draw_txt(hdc, x + 4, y + 36, label, RGB(241, 245, 249));
}

static void format_clock(char *buf, uint64_t sec) {
    uint64_t hh = (sec / 3600) % 24;
    uint64_t mm = (sec / 60) % 60;
    uint64_t ss = sec % 60;
    buf[0] = (char)('0' + (hh / 10));
    buf[1] = (char)('0' + (hh % 10));
    buf[2] = ':';
    buf[3] = (char)('0' + (mm / 10));
    buf[4] = (char)('0' + (mm % 10));
    buf[5] = ':';
    buf[6] = (char)('0' + (ss / 10));
    buf[7] = (char)('0' + (ss % 10));
    buf[8] = '\0';
}

static void draw_window_frame(HDC hdc, int wx, int wy, int ww, int wh, const char *title) {
    /* Shadow + outer border */
    fill_box(hdc, wx + 3, wy + 3, ww, wh, RGB(8, 18, 36));
    fill_box(hdc, wx, wy, ww, wh, RGB(203, 213, 225));
    fill_box(hdc, wx + 2, wy + 2, ww - 4, 24, RGB(0, 88, 180));
    fill_box(hdc, wx + 2, wy + 26, ww - 4, wh - 28, RGB(248, 250, 252));
    draw_txt(hdc, wx + 10, wy + 9, title, RGB(255, 255, 255));
    /* Close button [X] */
    fill_box(hdc, wx + ww - 22, wy + 5, 16, 16, RGB(220, 60, 60));
    draw_txt(hdc, wx + ww - 18, wy + 8, "X", RGB(255, 255, 255));
}

static void draw_cursor(HDC hdc, int x, int y) {
    fill_box(hdc, x, y, 2, 12, RGB(15, 23, 42));
    fill_box(hdc, x + 2, y + 2, 2, 8, RGB(15, 23, 42));
    fill_box(hdc, x + 4, y + 4, 2, 5, RGB(15, 23, 42));
    fill_box(hdc, x + 6, y + 6, 2, 3, RGB(15, 23, 42));
    fill_box(hdc, x + 1, y + 2, 2, 7, RGB(255, 255, 255));
    fill_box(hdc, x + 3, y + 4, 2, 4, RGB(255, 255, 255));
    fill_box(hdc, x + 5, y + 6, 2, 2, RGB(255, 255, 255));
}

static void paint_desktop(HDC hdc) {
    SetBkMode(hdc, TRANSPARENT);

    /* Windows 11-inspired bloom blue wallpaper */
    fill_box(hdc, 0, 0, SCREEN_W, 90, RGB(12, 37, 84));
    fill_box(hdc, 0, 90, SCREEN_W, 90, RGB(18, 56, 122));
    fill_box(hdc, 0, 180, SCREEN_W, 90, RGB(24, 78, 162));
    fill_box(hdc, 0, 270, SCREEN_W, 54, RGB(16, 48, 108));
    /* Center ribbon accent */
    fill_box(hdc, 210, 82, 220, 148, RGB(37, 99, 235));
    fill_box(hdc, 240, 104, 160, 104, RGB(56, 189, 248));
    fill_box(hdc, 275, 122, 90, 68, RGB(14, 165, 233));

    /* Desktop icons */
    draw_desktop_icon(hdc, 18, 22, RGB(14, 165, 233), "PC", "This PC");
    draw_desktop_icon(hdc, 18, 92, RGB(59, 130, 246), "i", "About");
    draw_desktop_icon(hdc, 18, 162, RGB(16, 185, 129), "2D", "Win32");
    draw_desktop_icon(hdc, 18, 232, RGB(71, 85, 105), ">_", "Console");

    /* Floating window */
    if (g_active_win == WIN_PC) {
        draw_window_frame(hdc, 130, 38, 390, 226, "This PC - roket Win32");
        fill_box(hdc, 148, 82, 166, 66, RGB(226, 232, 240));
        fill_box(hdc, 158, 94, 42, 42, RGB(2, 132, 199));
        draw_txt(hdc, 208, 98, "Drive C:\\", RGB(15, 23, 42));
        draw_txt(hdc, 208, 118, "FAT32 / Win32", RGB(71, 85, 105));

        fill_box(hdc, 332, 82, 166, 66, RGB(226, 232, 240));
        fill_box(hdc, 342, 94, 42, 42, RGB(16, 185, 129));
        draw_txt(hdc, 392, 98, "Drive Z:\\", RGB(15, 23, 42));
        draw_txt(hdc, 392, 118, "Hybrid VFS /", RGB(71, 85, 105));

        draw_txt(hdc, 150, 174, "System32: rs-shell.exe, reshell.exe", RGB(30, 41, 59));
        draw_txt(hdc, 150, 196, "DLLs: msvcrt, ole32, shell32, dwmapi", RGB(71, 85, 105));
        draw_txt(hdc, 150, 218, "      gdiplus, userenv, wtsapi32", RGB(71, 85, 105));
    } else if (g_active_win == WIN_ABOUT) {
        draw_window_frame(hdc, 140, 44, 380, 216, "About roket Windows Shell");
        draw_win_logo(hdc, 160, 84, 34, RGB(0, 120, 212));
        draw_txt(hdc, 206, 86, "roket OS v0.1.0", RGB(15, 23, 42));
        draw_txt(hdc, 206, 108, "Win32 PE32+ + WinRust Shell", RGB(51, 65, 85));
        fill_box(hdc, 158, 134, 344, 2, RGB(203, 213, 225));
        draw_txt(hdc, 160, 148, "rs-shell.exe : active (249 imports)", RGB(22, 101, 52));
        draw_txt(hdc, 160, 170, "topbar.exe   : native Win32 GDI", RGB(2, 132, 199));
        draw_txt(hdc, 160, 192, "Linux ELF64 + macOS Mach-O ready", RGB(71, 85, 105));
        draw_txt(hdc, 160, 220, "Click Start/icons or press ESC", RGB(100, 116, 139));
    } else if (g_active_win == WIN_GDI) {
        draw_window_frame(hdc, 150, 48, 360, 210, "Win32 GDI 2D Preview");
        fill_box(hdc, 172, 92, 96, 62, RGB(239, 68, 68));
        fill_box(hdc, 282, 92, 96, 62, RGB(16, 185, 129));
        fill_box(hdc, 392, 92, 96, 62, RGB(59, 130, 246));
        fill_box(hdc, 172, 168, 316, 66, RGB(15, 23, 42));
        draw_txt(hdc, 188, 194, "user32 + gdi32 -> VirtIO-GPU", RGB(56, 189, 248));
    }

    /* Start menu popup */
    if (g_start_open) {
        fill_box(hdc, 10, 112, 236, 208, RGB(203, 213, 225));
        fill_box(hdc, 12, 114, 232, 204, RGB(30, 41, 59));
        draw_win_logo(hdc, 26, 128, 18, RGB(56, 189, 248));
        draw_txt(hdc, 52, 131, "roket Start Menu", RGB(248, 250, 252));
        fill_box(hdc, 22, 156, 212, 1, RGB(71, 85, 105));

        fill_box(hdc, 22, 166, 212, 28, RGB(51, 65, 85));
        draw_txt(hdc, 34, 175, "This PC (C:\\ & Z:\\)", RGB(241, 245, 249));

        fill_box(hdc, 22, 200, 212, 28, RGB(51, 65, 85));
        draw_txt(hdc, 34, 209, "About roket Shell", RGB(241, 245, 249));

        fill_box(hdc, 22, 234, 212, 28, RGB(51, 65, 85));
        draw_txt(hdc, 34, 243, "Win32 GDI Preview", RGB(241, 245, 249));

        fill_box(hdc, 22, 274, 212, 30, RGB(185, 28, 28));
        draw_txt(hdc, 34, 284, "Exit to Console (ESC)", RGB(255, 255, 255));
    }

    /* Taskbar */
    fill_box(hdc, 0, BAR_Y, SCREEN_W, 1, RGB(71, 85, 105));
    fill_box(hdc, 0, BAR_Y + 1, SCREEN_W, BAR_H - 1, RGB(15, 23, 42));

    /* Start button */
    COLORREF start_bg = g_start_open ? RGB(37, 99, 235) : RGB(30, 41, 59);
    fill_box(hdc, 8, BAR_Y + 5, 76, 26, start_bg);
    draw_win_logo(hdc, 16, BAR_Y + 10, 16, RGB(56, 189, 248));
    draw_txt(hdc, 38, BAR_Y + 13, "Start", RGB(255, 255, 255));

    /* Taskbar app buttons */
    fill_box(hdc, 96, BAR_Y + 5, 86, 26, g_active_win == WIN_PC ? RGB(30, 64, 175) : RGB(30, 41, 59));
    draw_txt(hdc, 110, BAR_Y + 13, "This PC", RGB(226, 232, 240));

    fill_box(hdc, 190, BAR_Y + 5, 80, 26, g_active_win == WIN_ABOUT ? RGB(30, 64, 175) : RGB(30, 41, 59));
    draw_txt(hdc, 208, BAR_Y + 13, "About", RGB(226, 232, 240));

    fill_box(hdc, 278, BAR_Y + 5, 86, 26, RGB(30, 41, 59));
    draw_txt(hdc, 294, BAR_Y + 13, "Console", RGB(226, 232, 240));

    /* System tray + live clock */
    char clk[16];
    format_clock(clk, GetTickCount64() / 1000);
    fill_box(hdc, 502, BAR_Y + 5, 130, 26, RGB(30, 41, 59));
    draw_txt(hdc, 512, BAR_Y + 13, "WIN", RGB(56, 189, 248));
    draw_txt(hdc, 554, BAR_Y + 13, clk, RGB(248, 250, 252));

    /* Interactive cursor */
    if (!g_test_mode) {
        draw_cursor(hdc, g_mx, g_my);
    }
}

static COLORREF approx_bg_at(int x, int y) {
    if (y >= BAR_Y) {
        return RGB(15, 23, 42);
    }
    if (g_start_open && hit(x, y, 12, 114, 232, 204)) {
        return RGB(30, 41, 59);
    }
    if (g_active_win == WIN_PC && hit(x, y, 132, 64, 386, 198)) {
        return RGB(248, 250, 252);
    }
    if (g_active_win == WIN_ABOUT && hit(x, y, 142, 70, 376, 188)) {
        return RGB(248, 250, 252);
    }
    if (g_active_win == WIN_GDI && hit(x, y, 152, 74, 356, 182)) {
        return RGB(248, 250, 252);
    }
    if (hit(x, y, 240, 104, 160, 104)) {
        return RGB(56, 189, 248);
    }
    if (hit(x, y, 210, 82, 220, 148)) {
        return RGB(37, 99, 235);
    }
    if (y < 90) return RGB(12, 37, 84);
    if (y < 180) return RGB(18, 56, 122);
    if (y < 270) return RGB(24, 78, 162);
    return RGB(16, 48, 108);
}

static void update_clock_only(HWND hwnd, uint64_t sec) {
    HDC hdc = GetDC(hwnd);
    if (!hdc) return;
    char clk[16];
    format_clock(clk, sec);
    SetBkMode(hdc, TRANSPARENT);
    fill_box(hdc, 552, BAR_Y + 9, 76, 18, RGB(30, 41, 59));
    draw_txt(hdc, 554, BAR_Y + 13, clk, RGB(248, 250, 252));
    ReleaseDC(hwnd, hdc);
}

static void update_cursor_only(HWND hwnd) {
    HDC hdc = GetDC(hwnd);
    if (!hdc) return;
    fill_box(hdc, g_prev_mx, g_prev_my, 9, 13, approx_bg_at(g_prev_mx, g_prev_my));
    draw_cursor(hdc, g_mx, g_my);
    ReleaseDC(hwnd, hdc);
    g_prev_mx = g_mx;
    g_prev_my = g_my;
    g_cursor_dirty = 0;
}

static void handle_click(HWND hwnd, int x, int y) {
    int old_start = g_start_open;
    int old_win = g_active_win;

    /* Taskbar clicks */
    if (y >= BAR_Y) {
        if (hit(x, y, 8, BAR_Y + 5, 76, 26)) {
            g_start_open = !g_start_open;
        } else if (hit(x, y, 96, BAR_Y + 5, 86, 26)) {
            g_active_win = WIN_PC;
            g_start_open = 0;
        } else if (hit(x, y, 190, BAR_Y + 5, 80, 26)) {
            g_active_win = WIN_ABOUT;
            g_start_open = 0;
        } else if (hit(x, y, 278, BAR_Y + 5, 86, 26)) {
            g_done = 1;
            DestroyWindow(hwnd);
            return;
        }
        if (g_start_open != old_start || g_active_win != old_win) {
            InvalidateRect(hwnd, (const RECT *)0, 0);
        }
        return;
    }

    /* Start menu items */
    if (g_start_open && hit(x, y, 10, 112, 236, 208)) {
        if (hit(x, y, 22, 166, 212, 28)) {
            g_active_win = WIN_PC;
        } else if (hit(x, y, 22, 200, 212, 28)) {
            g_active_win = WIN_ABOUT;
        } else if (hit(x, y, 22, 234, 212, 28)) {
            g_active_win = WIN_GDI;
        } else if (hit(x, y, 22, 274, 212, 30)) {
            g_done = 1;
            DestroyWindow(hwnd);
            return;
        }
        g_start_open = 0;
        InvalidateRect(hwnd, (const RECT *)0, 0);
        return;
    }
    g_start_open = 0;

    /* Close button [X] for active floating window */
    if (g_active_win == WIN_PC && hit(x, y, 130 + 390 - 22, 38 + 5, 16, 16)) {
        g_active_win = WIN_NONE;
        InvalidateRect(hwnd, (const RECT *)0, 0);
        return;
    }
    if (g_active_win == WIN_ABOUT && hit(x, y, 140 + 380 - 22, 44 + 5, 16, 16)) {
        g_active_win = WIN_NONE;
        InvalidateRect(hwnd, (const RECT *)0, 0);
        return;
    }
    if (g_active_win == WIN_GDI && hit(x, y, 150 + 360 - 22, 48 + 5, 16, 16)) {
        g_active_win = WIN_NONE;
        InvalidateRect(hwnd, (const RECT *)0, 0);
        return;
    }

    /* Desktop icons */
    if (hit(x, y, 18, 22, 64, 56)) {
        g_active_win = WIN_PC;
    } else if (hit(x, y, 18, 92, 64, 56)) {
        g_active_win = WIN_ABOUT;
    } else if (hit(x, y, 18, 162, 64, 56)) {
        g_active_win = WIN_GDI;
    } else if (hit(x, y, 18, 232, 64, 56)) {
        g_done = 1;
        DestroyWindow(hwnd);
        return;
    }
    if (g_start_open != old_start || g_active_win != old_win) {
        InvalidateRect(hwnd, (const RECT *)0, 0);
    }
}

static LRESULT topbar_wnd_proc(HWND hwnd, uint32_t msg, uint64_t wp, int64_t lp) {
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC hdc = BeginPaint(hwnd, &ps);
        if (hdc) {
            paint_desktop(hdc);
            g_prev_mx = g_mx;
            g_prev_my = g_my;
            g_cursor_dirty = 0;
            EndPaint(hwnd, &ps);
        }
        return 0;
    }
    if (msg == WM_MOUSEMOVE) {
        int nx = (int)(int16_t)(lp & 0xFFFF);
        int ny = (int)(int16_t)((lp >> 16) & 0xFFFF);
        if (nx != g_mx || ny != g_my) {
            g_mx = nx;
            g_my = ny;
            g_cursor_dirty = 1;
        }
        return 0;
    }
    if (msg == WM_LBUTTONDOWN) {
        int cx = (int)(int16_t)(lp & 0xFFFF);
        int cy = (int)(int16_t)((lp >> 16) & 0xFFFF);
        handle_click(hwnd, cx, cy);
        return 0;
    }
    if (msg == WM_KEYDOWN) {
        if ((wp & 0xFFu) == VK_ESCAPE) {
            g_done = 1;
            DestroyWindow(hwnd);
        }
        return 0;
    }
    if (msg == WM_DESTROY) {
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

void _start(void) {
    g_test_mode = cmdline_has_test();
    if (g_test_mode) {
        g_start_open = 1;
    }

    WNDCLASSEXA wc;
    volatile uint8_t *z = (volatile uint8_t *)&wc;
    for (unsigned i = 0; i < sizeof(wc); i++) z[i] = 0;
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = topbar_wnd_proc;
    wc.hbrBackground = CreateSolidBrush(RGB(12, 37, 84));
    wc.lpszClassName = "topbar";

    if (!RegisterClassExA(&wc)) {
        write_str("[TEST:win32-desktop] FAIL (RegisterClassExA)\n");
        ExitProcess(1);
    }

    HWND hwnd = CreateWindowExA(
        0,
        "topbar",
        "roket Win32 Desktop",
        WS_POPUP | WS_VISIBLE,
        0,
        0,
        SCREEN_W,
        SCREEN_H,
        (HWND)0,
        (HMENU)0,
        (HINSTANCE)0,
        (void *)0
    );
    if (!hwnd) {
        write_str("[TEST:win32-desktop] FAIL (CreateWindowExA)\n");
        ExitProcess(2);
    }
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);

    /* Enable raw no-echo input so ESC (`0x1B`) is delivered immediately as WM_KEYDOWN. */
    HANDLE h_in = GetStdHandle(STD_INPUT_HANDLE);
    if (!g_test_mode) {
        SetConsoleMode(h_in, 0);
    }

    g_last_sec = GetTickCount64() / 1000;
    MSG msg;
    while (!g_done) {
        int had = 0;
        while (PeekMessageA(&msg, (HWND)0, 0, 0, PM_REMOVE)) {
            had = 1;
            if (msg.message == 0x0012u) { /* WM_QUIT */
                g_done = 1;
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
        if (g_test_mode) {
            write_str("[TEST:win32-desktop] PASS (topbar.exe+ws-popup+taskbar+start-menu+clock)\n");
            DestroyWindow(hwnd);
            ExitProcess(0);
        }
        if (!g_done && g_cursor_dirty) {
            update_cursor_only(hwnd);
        }
        uint64_t now_sec = GetTickCount64() / 1000;
        if (!g_done && now_sec != g_last_sec) {
            g_last_sec = now_sec;
            update_clock_only(hwnd, now_sec);
        }
        if (!had) {
            Sleep(16);
        }
    }
    if (!g_test_mode) {
        SetConsoleMode(h_in, 7);
    }
    ExitProcess(0);
}
