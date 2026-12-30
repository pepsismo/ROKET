#include <stdint.h>

typedef void *HWND;
typedef void *HDC;
typedef void *HBRUSH;
typedef void *HBITMAP;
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

typedef struct {
    uint32_t biSize;
    int32_t  biWidth;
    int32_t  biHeight;
    uint16_t biPlanes;
    uint16_t biBitCount;
    uint32_t biCompression;
    uint32_t biSizeImage;
    int32_t  biXPelsPerMeter;
    int32_t  biYPelsPerMeter;
    uint32_t biClrUsed;
    uint32_t biClrImportant;
} BITMAPINFOHEADER;

typedef struct {
    BITMAPINFOHEADER bmiHeader;
    uint32_t bmiColors[1];
} BITMAPINFO;

#define RGB(r, g, b) ((COLORREF)(((uint32_t)(r) & 0xFFu) | (((uint32_t)(g) & 0xFFu) << 8) | (((uint32_t)(b) & 0xFFu) << 16)))
#define ARGB(r, g, b) (((uint32_t)(r) << 16) | ((uint32_t)(g) << 8) | (uint32_t)(b))
#define WS_VISIBLE   0x10000000u
#define WS_POPUP     0x80000000u
#define SW_SHOW      5
#define PM_REMOVE    1
#define SRCCOPY      0x00CC0020u
#define DIB_RGB_COLORS 0
#define WM_DESTROY     0x0002u
#define WM_PAINT       0x000Fu
#define WM_KEYDOWN     0x0100u
#define WM_MOUSEMOVE   0x0200u
#define WM_LBUTTONDOWN 0x0201u
#define STD_INPUT_HANDLE  ((uint32_t)-10)
#define STD_OUTPUT_HANDLE ((uint32_t)-11)
#define VK_ESCAPE 27

__declspec(dllimport) HANDLE GetStdHandle(uint32_t nStdHandle);
__declspec(dllimport) int SetConsoleMode(HANDLE hConsoleHandle, uint32_t dwMode);
__declspec(dllimport) uint16_t *GetCommandLineW(void);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, uint32_t nBytes, uint32_t *lpWritten, void *lpOverlapped);
__declspec(dllimport) void ExitProcess(uint32_t code);
__declspec(dllimport) uint64_t GetTickCount64(void);
__declspec(dllimport) void Sleep(uint32_t ms);

__declspec(dllimport) HDC GetDC(HWND hWnd);
__declspec(dllimport) int ReleaseDC(HWND hWnd, HDC hDC);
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
__declspec(dllimport) HGDIOBJ SelectObject(HDC hdc, HGDIOBJ h);
__declspec(dllimport) HDC CreateCompatibleDC(HDC hdc);
__declspec(dllimport) int DeleteDC(HDC hdc);
__declspec(dllimport) HBITMAP CreateDIBSection(HDC hdc, const BITMAPINFO *pbmi, uint32_t usage, void **ppvBits, HANDLE hSection, uint32_t offset);
__declspec(dllimport) int BitBlt(HDC hdc, int x, int y, int cx, int cy, HDC hdcSrc, int x1, int y1, uint32_t rop);

#define SCREEN_W 640
#define SCREEN_H 360
#define BAR_Y    318
#define BAR_H    42

#define WIN_NONE   0
#define WIN_PC     1
#define WIN_ABOUT  2
#define WIN_GDI    3

/* 32-bit top-down ARGB buffers */
static HDC g_back_dc = (HDC)0;
static uint32_t *g_back = (uint32_t *)0; /* clean scene without cursor */
static uint32_t *g_wall = (uint32_t *)0; /* cached wallpaper DIB (rendered once) */
static HDC g_cur_dc = (HDC)0;
static uint32_t *g_cur = (uint32_t *)0;  /* 16x16 cursor composite patch */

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

/* Minimal crisp 5x7 ASCII bitmap font (32..126) */
static const uint8_t FONT5X7[95][5] = {
    {0x00,0x00,0x00,0x00,0x00},{0x00,0x00,0x5F,0x00,0x00},{0x00,0x07,0x00,0x07,0x00},{0x14,0x7F,0x14,0x7F,0x14},
    {0x24,0x2A,0x7F,0x2A,0x12},{0x23,0x13,0x08,0x64,0x62},{0x36,0x49,0x55,0x22,0x50},{0x00,0x05,0x03,0x00,0x00},
    {0x00,0x1C,0x22,0x41,0x00},{0x00,0x41,0x22,0x1C,0x00},{0x08,0x2A,0x1C,0x2A,0x08},{0x08,0x08,0x3E,0x08,0x08},
    {0x00,0x50,0x30,0x00,0x00},{0x08,0x08,0x08,0x08,0x08},{0x00,0x60,0x60,0x00,0x00},{0x20,0x10,0x08,0x04,0x02},
    {0x3E,0x51,0x49,0x45,0x3E},{0x00,0x42,0x7F,0x40,0x00},{0x42,0x61,0x51,0x49,0x46},{0x21,0x41,0x45,0x4B,0x31},
    {0x18,0x14,0x12,0x7F,0x10},{0x27,0x45,0x45,0x45,0x39},{0x3C,0x4A,0x49,0x49,0x30},{0x01,0x71,0x09,0x05,0x03},
    {0x36,0x49,0x49,0x49,0x36},{0x06,0x49,0x49,0x29,0x1E},{0x00,0x36,0x36,0x00,0x00},{0x00,0x56,0x36,0x00,0x00},
    {0x08,0x14,0x22,0x41,0x00},{0x14,0x14,0x14,0x14,0x14},{0x00,0x41,0x22,0x14,0x08},{0x02,0x01,0x51,0x09,0x06},
    {0x32,0x49,0x79,0x41,0x3E},{0x7E,0x11,0x11,0x11,0x7E},{0x7F,0x49,0x49,0x49,0x36},{0x3E,0x41,0x41,0x41,0x22},
    {0x7F,0x41,0x41,0x22,0x1C},{0x7F,0x49,0x49,0x49,0x41},{0x7F,0x09,0x09,0x09,0x01},{0x3E,0x41,0x49,0x49,0x7A},
    {0x7F,0x08,0x08,0x08,0x7F},{0x00,0x41,0x7F,0x41,0x00},{0x20,0x40,0x41,0x3F,0x01},{0x7F,0x08,0x14,0x22,0x41},
    {0x7F,0x40,0x40,0x40,0x40},{0x7F,0x02,0x04,0x02,0x7F},{0x7F,0x04,0x08,0x10,0x7F},{0x3E,0x41,0x41,0x41,0x3E},
    {0x7F,0x09,0x09,0x09,0x06},{0x3E,0x41,0x51,0x21,0x5E},{0x7F,0x09,0x19,0x29,0x46},{0x46,0x49,0x49,0x49,0x31},
    {0x01,0x01,0x7F,0x01,0x01},{0x3F,0x40,0x40,0x40,0x3F},{0x1F,0x20,0x40,0x20,0x1F},{0x3F,0x40,0x38,0x40,0x3F},
    {0x63,0x14,0x08,0x14,0x63},{0x07,0x08,0x70,0x08,0x07},{0x61,0x51,0x49,0x45,0x43},{0x00,0x7F,0x41,0x41,0x00},
    {0x02,0x04,0x08,0x10,0x20},{0x00,0x41,0x41,0x7F,0x00},{0x04,0x02,0x01,0x02,0x04},{0x40,0x40,0x40,0x40,0x40},
    {0x00,0x01,0x02,0x04,0x00},{0x20,0x54,0x54,0x54,0x78},{0x7F,0x48,0x44,0x44,0x38},{0x38,0x44,0x44,0x44,0x20},
    {0x38,0x44,0x44,0x48,0x7F},{0x38,0x54,0x54,0x54,0x18},{0x08,0x7E,0x09,0x01,0x02},{0x0C,0x52,0x52,0x52,0x3E},
    {0x7F,0x08,0x04,0x04,0x78},{0x00,0x44,0x7D,0x40,0x00},{0x20,0x40,0x44,0x3D,0x00},{0x7F,0x10,0x28,0x44,0x00},
    {0x00,0x41,0x7F,0x40,0x00},{0x7C,0x04,0x18,0x04,0x78},{0x7C,0x08,0x04,0x04,0x78},{0x38,0x44,0x44,0x44,0x38},
    {0x7C,0x14,0x14,0x14,0x08},{0x08,0x14,0x14,0x18,0x7C},{0x7C,0x08,0x04,0x04,0x08},{0x48,0x54,0x54,0x54,0x20},
    {0x04,0x3F,0x44,0x40,0x20},{0x3C,0x40,0x40,0x20,0x7C},{0x1C,0x20,0x40,0x20,0x1C},{0x3C,0x40,0x30,0x40,0x3C},
    {0x44,0x28,0x10,0x28,0x44},{0x0C,0x50,0x50,0x50,0x3C},{0x44,0x64,0x54,0x4C,0x44},{0x00,0x08,0x36,0x41,0x00},
    {0x00,0x00,0x7F,0x00,0x00},{0x00,0x41,0x36,0x08,0x00},{0x10,0x08,0x08,0x10,0x08}
};

static const char CURSOR_BMP[14][10] = {
    "X.........",
    "XX........",
    "XWX.......",
    "XWWX......",
    "XWWWX.....",
    "XWWWWX....",
    "XWWWWWX...",
    "XWWWWWWX..",
    "XWWWXXXXX.",
    "XWXWX.....",
    "XX..WX....",
    "X...WX....",
    ".....XX...",
    "..........",
};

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

static int hit(int x, int y, int rx, int ry, int rw, int rh) {
    return x >= rx && x < rx + rw && y >= ry && y < ry + rh;
}

static inline uint32_t blend_rgb(uint32_t dst, uint32_t src, uint32_t alpha) {
    uint32_t inv = 255u - alpha;
    uint32_t sr = (src >> 16) & 0xFFu, sg = (src >> 8) & 0xFFu, sb = src & 0xFFu;
    uint32_t dr = (dst >> 16) & 0xFFu, dg = (dst >> 8) & 0xFFu, db = dst & 0xFFu;
    uint32_t r = (sr * alpha + dr * inv) / 255u;
    uint32_t g = (sg * alpha + dg * inv) / 255u;
    uint32_t b = (sb * alpha + db * inv) / 255u;
    return (r << 16) | (g << 8) | b;
}

static inline void put_px_a(int x, int y, uint32_t rgb, uint32_t a) {
    if ((unsigned)x >= SCREEN_W || (unsigned)y >= SCREEN_H) return;
    uint32_t idx = (uint32_t)y * SCREEN_W + (uint32_t)x;
    g_back[idx] = (a >= 255u) ? rgb : blend_rgb(g_back[idx], rgb, a);
}

static void fill_rrect(int x, int y, int w, int h, int r, uint32_t rgb, uint32_t a) {
    if (r < 0) r = 0;
    if (r > w / 2) r = w / 2;
    if (r > h / 2) r = h / 2;
    int r2 = r * r;
    for (int py = 0; py < h; py++) {
        int dy = 0;
        if (py < r) dy = r - py;
        else if (py >= h - r) dy = py - (h - r - 1);
        for (int px = 0; px < w; px++) {
            int dx = 0;
            if (px < r) dx = r - px;
            else if (px >= w - r) dx = px - (w - r - 1);
            if (dx > 0 && dy > 0 && (dx * dx + dy * dy) > r2) continue;
            put_px_a(x + px, y + py, rgb, a);
        }
    }
}

static void draw_rrect_border(int x, int y, int w, int h, int r, uint32_t rgb, uint32_t a) {
    for (int px = r; px < w - r; px++) {
        put_px_a(x + px, y, rgb, a);
        put_px_a(x + px, y + h - 1, rgb, a);
    }
    for (int py = r; py < h - r; py++) {
        put_px_a(x, y + py, rgb, a);
        put_px_a(x + w - 1, y + py, rgb, a);
    }
}

static void draw_shadow(int x, int y, int w, int h, int r) {
    fill_rrect(x + 4, y + 6, w, h, r + 2, 0x000000, 48);
    fill_rrect(x + 2, y + 3, w, h, r + 1, 0x000000, 64);
}

static void draw_text(int x, int y, const char *s, uint32_t rgb) {
    int cx = x;
    for (int i = 0; s[i]; i++) {
        unsigned char ch = (unsigned char)s[i];
        if (ch < 32 || ch > 126) ch = '?';
        const uint8_t *col = FONT5X7[ch - 32];
        for (int gx = 0; gx < 5; gx++) {
            uint8_t bits = col[gx];
            for (int gy = 0; gy < 7; gy++) {
                if (bits & (1u << gy)) {
                    put_px_a(cx + gx, y + gy, rgb, 255);
                }
            }
        }
        cx += 6;
    }
}

static void draw_win11_logo(int x, int y, int sz) {
    int g = 2;
    int p = (sz - g) / 2;
    fill_rrect(x, y, p, p, 2, 0x60CDFF, 255);
    fill_rrect(x + p + g, y, p, p, 2, 0x38BDF8, 255);
    fill_rrect(x, y + p + g, p, p, 2, 0x0EA5E9, 255);
    fill_rrect(x + p + g, y + p + g, p, p, 2, 0x0284C7, 255);
}

static void draw_wallpaper_to(uint32_t *dst) {
    for (int y = 0; y < SCREEN_H; y++) {
        int vy = y - 165;
        int vy2 = y - 240;
        for (int x = 0; x < SCREEN_W; x++) {
            /* Base deep Windows 11 midnight blue gradient */
            uint32_t r = 10 + (uint32_t)(y * 12 / SCREEN_H);
            uint32_t g = 20 + (uint32_t)(y * 22 / SCREEN_H);
            uint32_t b = 46 + (uint32_t)(y * 40 / SCREEN_H);

            /* Primary center cobalt/cyan bloom */
            int dx = (x - 320) * 3 / 4;
            int d2 = dx * dx + vy * vy;
            if (d2 < 32000) {
                uint32_t k = (uint32_t)(32000 - d2) / 145;
                r += (k * 16) / 220;
                g += (k * 125) / 220;
                b += (k * 230) / 220;
            }
            /* Secondary right-side indigo/cyan ribbon glow */
            int dx2 = (x - 420) * 2 / 3;
            int d2b = dx2 * dx2 + vy2 * vy2;
            if (d2b < 24000) {
                uint32_t k = (uint32_t)(24000 - d2b) / 180;
                r += (k * 70) / 220;
                g += (k * 55) / 220;
                b += (k * 195) / 220;
            }
            /* Subtle bottom-left teal accent */
            int dx3 = x - 120;
            int dy3 = y - 280;
            int d2c = dx3 * dx3 + dy3 * dy3;
            if (d2c < 20000) {
                uint32_t k = (uint32_t)(20000 - d2c) / 200;
                r += (k * 10) / 220;
                g += (k * 85) / 220;
                b += (k * 120) / 220;
            }
            if (r > 255) r = 255;
            if (g > 255) g = 255;
            if (b > 255) b = 255;
            dst[y * SCREEN_W + x] = (r << 16) | (g << 8) | b;
        }
    }
}

static void copy_wallpaper(void) {
    if (!g_wall) {
        draw_wallpaper_to(g_back);
        return;
    }
    uint64_t *dst64 = (uint64_t *)g_back;
    const uint64_t *src64 = (const uint64_t *)g_wall;
    const uint32_t count64 = (SCREEN_W * SCREEN_H) / 2;
    for (uint32_t i = 0; i < count64; i++) {
        dst64[i] = src64[i];
    }
}

static void draw_icon(int x, int y, uint32_t c1, const char *glyph, const char *label) {
    fill_rrect(x + 12, y, 36, 36, 9, 0x0F172A, 150);
    draw_rrect_border(x + 12, y, 36, 36, 9, 0xFFFFFF, 40);
    fill_rrect(x + 16, y + 4, 28, 28, 7, c1, 235);
    draw_text(x + 24, y + 14, glyph, 0xFFFFFF);
    draw_text(x + 8, y + 42, label, 0xE2E8F0);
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

static void draw_mica_window(int x, int y, int w, int h, const char *title) {
    draw_shadow(x, y, w, h, 10);
    fill_rrect(x, y, w, h, 10, 0x1E2430, 232);
    draw_rrect_border(x, y, w, h, 10, 0x94A3B8, 70);
    /* Integrated top title area */
    fill_rrect(x + 1, y + 1, w - 2, 30, 9, 0x262E3D, 220);
    draw_text(x + 14, y + 12, title, 0xF1F5F9);
    /* Close button */
    fill_rrect(x + w - 28, y + 6, 20, 18, 5, 0xDC2626, 210);
    draw_text(x + w - 21, y + 11, "X", 0xFFFFFF);
}

static void render_scene(void) {
    copy_wallpaper();

    /* Subtle desktop icons on the left */
    draw_icon(14, 18, 0x0284C7, "PC", "This PC");
    draw_icon(14, 84, 0x3B82F6, "i",  "About");
    draw_icon(14, 150, 0x10B981, "2D", "Win32");
    draw_icon(14, 216, 0x475569, ">_", "Shell");

    /* Floating Windows 11 Dark Mica window */
    if (g_active_win == WIN_PC) {
        draw_mica_window(126, 36, 404, 228, "This PC  -  roket File Explorer");
        fill_rrect(144, 82, 174, 70, 8, 0x334155, 190);
        fill_rrect(156, 98, 36, 36, 7, 0x0EA5E9, 255);
        draw_text(168, 112, "C:", 0xFFFFFF);
        draw_text(204, 102, "Local Disk C:", 0xF8FAFC);
        draw_text(204, 120, "FAT32 / Win32", 0x94A3B8);

        fill_rrect(334, 82, 174, 70, 8, 0x334155, 190);
        fill_rrect(346, 98, 36, 36, 7, 0x10B981, 255);
        draw_text(358, 112, "Z:", 0xFFFFFF);
        draw_text(394, 102, "Hybrid Root Z:", 0xF8FAFC);
        draw_text(394, 120, "VFS / POSIX", 0x94A3B8);

        fill_rrect(144, 168, 364, 78, 8, 0x0F172A, 150);
        draw_text(158, 182, "Shell   : rs-shell.exe (249 imports)", 0xE2E8F0);
        draw_text(158, 200, "Desktop : topbar.exe (DIB + BitBlt)", 0x60CDFF);
        draw_text(158, 218, "DLLs    : msvcrt ole32 shell32 dwmapi", 0x94A3B8);
    } else if (g_active_win == WIN_ABOUT) {
        draw_mica_window(136, 40, 392, 220, "About roket OS  -  Win11 Desktop");
        draw_win11_logo(158, 86, 40);
        draw_text(212, 92, "roket OS v0.1.0", 0xF8FAFC);
        draw_text(212, 112, "Hybrid Kernel + WinRust Shell", 0x93C5FD);
        fill_rrect(154, 140, 356, 1, 0, 0x64748B, 90);
        fill_rrect(154, 154, 356, 62, 8, 0x0F172A, 145);
        draw_text(168, 166, "Win32 PE32+  : active (rs-shell)", 0x4ADE80);
        draw_text(168, 184, "Linux ELF64  : ready (GTK3/Wayland)", 0x60CDFF);
        draw_text(168, 202, "macOS Mach-O : ready (libSystem)", 0xC084FC);
        draw_text(158, 232, "Move mouse, click Start, or press ESC", 0x94A3B8);
    } else if (g_active_win == WIN_GDI) {
        draw_mica_window(146, 46, 372, 210, "Win32 GDI Graphics Preview");
        fill_rrect(166, 92, 102, 72, 10, 0xEF4444, 230);
        fill_rrect(281, 92, 102, 72, 10, 0x10B981, 230);
        fill_rrect(396, 92, 102, 72, 10, 0x3B82F6, 230);
        fill_rrect(166, 178, 332, 58, 8, 0x0F172A, 160);
        draw_text(184, 202, "32-bit DIB -> Single-Flush VirtIO-GPU", 0x60CDFF);
    }

    /* Centered Windows 11 Start Menu */
    if (g_start_open) {
        int sx = 178, sy = 76, sw = 284, sh = 234;
        draw_shadow(sx, sy, sw, sh, 12);
        fill_rrect(sx, sy, sw, sh, 12, 0x1C212B, 238);
        draw_rrect_border(sx, sy, sw, sh, 12, 0xCBD5E1, 60);
        /* Search pill */
        fill_rrect(sx + 16, sy + 14, sw - 32, 26, 13, 0x0F172A, 190);
        draw_text(sx + 30, sy + 24, "Search apps, files, settings...", 0x94A3B8);
        draw_text(sx + 18, sy + 52, "Pinned", 0xF1F5F9);
        /* 2x2 pinned tiles */
        fill_rrect(sx + 18, sy + 70, 118, 52, 8, 0x334155, 165);
        fill_rrect(sx + 30, sy + 82, 28, 28, 6, 0x0EA5E9, 240);
        draw_text(sx + 38, sy + 92, "PC", 0xFFFFFF);
        draw_text(sx + 68, sy + 92, "This PC", 0xF8FAFC);

        fill_rrect(sx + 148, sy + 70, 118, 52, 8, 0x334155, 165);
        fill_rrect(sx + 160, sy + 82, 28, 28, 6, 0x3B82F6, 240);
        draw_text(sx + 170, sy + 92, "i", 0xFFFFFF);
        draw_text(sx + 196, sy + 92, "About", 0xF8FAFC);

        fill_rrect(sx + 18, sy + 132, 118, 52, 8, 0x334155, 165);
        fill_rrect(sx + 30, sy + 144, 28, 28, 6, 0x10B981, 240);
        draw_text(sx + 38, sy + 154, "2D", 0xFFFFFF);
        draw_text(sx + 68, sy + 154, "Win32", 0xF8FAFC);

        fill_rrect(sx + 148, sy + 132, 118, 52, 8, 0x334155, 165);
        fill_rrect(sx + 160, sy + 144, 28, 28, 6, 0xDC2626, 240);
        draw_text(sx + 168, sy + 154, ">_", 0xFFFFFF);
        draw_text(sx + 196, sy + 154, "Console", 0xF8FAFC);

        fill_rrect(sx + 1, sy + sh - 36, sw - 2, 35, 10, 0x151922, 235);
        draw_text(sx + 20, sy + sh - 22, "roket", 0xE2E8F0);
        draw_text(sx + sw - 74, sy + sh - 22, "Exit (ESC)", 0xF87171);
    }

    /* Translucent centered Windows 11 Taskbar */
    fill_rrect(0, BAR_Y, SCREEN_W, 1, 0, 0xFFFFFF, 40);
    fill_rrect(0, BAR_Y + 1, SCREEN_W, BAR_H - 1, 0, 0x141923, 215);

    /* Centered taskbar pills */
    fill_rrect(222, BAR_Y + 6, 30, 30, 7, g_start_open ? 0x3B82F6 : 0x334155, g_start_open ? 210 : 120);
    draw_win11_logo(228, BAR_Y + 12, 18);

    fill_rrect(260, BAR_Y + 6, 34, 30, 7, g_active_win == WIN_PC ? 0x2563EB : 0x334155, g_active_win == WIN_PC ? 210 : 110);
    draw_text(271, BAR_Y + 17, "PC", 0xF8FAFC);

    fill_rrect(302, BAR_Y + 6, 34, 30, 7, g_active_win == WIN_ABOUT ? 0x2563EB : 0x334155, g_active_win == WIN_ABOUT ? 210 : 110);
    draw_text(316, BAR_Y + 17, "i", 0xF8FAFC);

    fill_rrect(344, BAR_Y + 6, 34, 30, 7, g_active_win == WIN_GDI ? 0x2563EB : 0x334155, g_active_win == WIN_GDI ? 210 : 110);
    draw_text(355, BAR_Y + 17, "2D", 0xF8FAFC);

    fill_rrect(386, BAR_Y + 6, 34, 30, 7, 0x334155, 110);
    draw_text(397, BAR_Y + 17, ">_", 0xE2E8F0);

    /* System tray pill with live clock */
    char clk[16];
    format_clock(clk, GetTickCount64() / 1000);
    fill_rrect(544, BAR_Y + 7, 88, 28, 7, 0x334155, 120);
    draw_text(556, BAR_Y + 17, clk, 0xF8FAFC);
}

static void draw_cursor_to_screen(HWND hwnd, int x, int y) {
    if (!g_cur || !g_back) return;
    HDC hdc = GetDC(hwnd);
    if (!hdc) return;
    for (int py = 0; py < 14; py++) {
        for (int px = 0; px < 10; px++) {
            int sx = x + px, sy = y + py;
            uint32_t bg = ((unsigned)sx < SCREEN_W && (unsigned)sy < SCREEN_H)
                ? g_back[sy * SCREEN_W + sx] : 0;
            char c = CURSOR_BMP[py][px];
            g_cur[py * 16 + px] = (c == 'X') ? 0x0F172A : (c == 'W') ? 0xFFFFFF : bg;
        }
    }
    BitBlt(hdc, x, y, 10, 14, g_cur_dc, 0, 0, SRCCOPY);
    ReleaseDC(hwnd, hdc);
}

static void restore_under_cursor(HWND hwnd, int x, int y) {
    HDC hdc = GetDC(hwnd);
    if (!hdc) return;
    BitBlt(hdc, x, y, 10, 14, g_back_dc, x, y, SRCCOPY);
    ReleaseDC(hwnd, hdc);
}

static void present_full(HWND hwnd) {
    HDC hdc = GetDC(hwnd);
    if (!hdc) return;
    BitBlt(hdc, 0, 0, SCREEN_W, SCREEN_H, g_back_dc, 0, 0, SRCCOPY);
    ReleaseDC(hwnd, hdc);
    if (!g_test_mode) {
        draw_cursor_to_screen(hwnd, g_mx, g_my);
        g_prev_mx = g_mx;
        g_prev_my = g_my;
        g_cursor_dirty = 0;
    }
}

static void update_clock_only(HWND hwnd, uint64_t sec) {
    char clk[16];
    format_clock(clk, sec);
    fill_rrect(544, BAR_Y + 7, 88, 28, 7, 0x334155, 255);
    draw_text(556, BAR_Y + 17, clk, 0xF8FAFC);
    HDC hdc = GetDC(hwnd);
    if (!hdc) return;
    BitBlt(hdc, 544, BAR_Y + 7, 88, 28, g_back_dc, 544, BAR_Y + 7, SRCCOPY);
    ReleaseDC(hwnd, hdc);
}

static void handle_click(HWND hwnd, int x, int y) {
    int old_start = g_start_open;
    int old_win = g_active_win;

    /* Taskbar centered buttons */
    if (y >= BAR_Y) {
        if (hit(x, y, 222, BAR_Y + 6, 30, 30)) {
            g_start_open = !g_start_open;
        } else if (hit(x, y, 260, BAR_Y + 6, 34, 30)) {
            g_active_win = WIN_PC; g_start_open = 0;
        } else if (hit(x, y, 302, BAR_Y + 6, 34, 30)) {
            g_active_win = WIN_ABOUT; g_start_open = 0;
        } else if (hit(x, y, 344, BAR_Y + 6, 34, 30)) {
            g_active_win = WIN_GDI; g_start_open = 0;
        } else if (hit(x, y, 386, BAR_Y + 6, 34, 30)) {
            g_done = 1; DestroyWindow(hwnd); return;
        }
        if (g_start_open != old_start || g_active_win != old_win) {
            InvalidateRect(hwnd, (const RECT *)0, 0);
        }
        return;
    }

    /* Start menu items */
    if (g_start_open && hit(x, y, 178, 76, 284, 234)) {
        if (hit(x, y, 196, 146, 118, 52)) g_active_win = WIN_PC;
        else if (hit(x, y, 326, 146, 118, 52)) g_active_win = WIN_ABOUT;
        else if (hit(x, y, 196, 208, 118, 52)) g_active_win = WIN_GDI;
        else if (hit(x, y, 326, 208, 118, 52) || hit(x, y, 380, 274, 82, 34)) {
            g_done = 1; DestroyWindow(hwnd); return;
        }
        g_start_open = 0;
        InvalidateRect(hwnd, (const RECT *)0, 0);
        return;
    }
    g_start_open = 0;

    /* Floating window [X] close button */
    if (g_active_win == WIN_PC && hit(x, y, 126 + 404 - 28, 36 + 6, 20, 18)) {
        g_active_win = WIN_NONE; InvalidateRect(hwnd, (const RECT *)0, 0); return;
    }
    if (g_active_win == WIN_ABOUT && hit(x, y, 136 + 392 - 28, 40 + 6, 20, 18)) {
        g_active_win = WIN_NONE; InvalidateRect(hwnd, (const RECT *)0, 0); return;
    }
    if (g_active_win == WIN_GDI && hit(x, y, 146 + 372 - 28, 46 + 6, 20, 18)) {
        g_active_win = WIN_NONE; InvalidateRect(hwnd, (const RECT *)0, 0); return;
    }

    /* Desktop icons */
    if (hit(x, y, 14, 18, 60, 56)) g_active_win = WIN_PC;
    else if (hit(x, y, 14, 84, 60, 56)) g_active_win = WIN_ABOUT;
    else if (hit(x, y, 14, 150, 60, 56)) g_active_win = WIN_GDI;
    else if (hit(x, y, 14, 216, 60, 56)) { g_done = 1; DestroyWindow(hwnd); return; }

    if (g_start_open != old_start || g_active_win != old_win) {
        InvalidateRect(hwnd, (const RECT *)0, 0);
    }
}

static LRESULT topbar_wnd_proc(HWND hwnd, uint32_t msg, uint64_t wp, int64_t lp) {
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC hdc = BeginPaint(hwnd, &ps);
        if (hdc && g_back) {
            render_scene();
            BitBlt(hdc, 0, 0, SCREEN_W, SCREEN_H, g_back_dc, 0, 0, SRCCOPY);
            EndPaint(hwnd, &ps);
            if (!g_test_mode) {
                draw_cursor_to_screen(hwnd, g_mx, g_my);
                g_prev_mx = g_mx;
                g_prev_my = g_my;
                g_cursor_dirty = 0;
            }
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

static int init_backbuffers(HWND hwnd) {
    HDC screen = GetDC(hwnd);
    if (!screen) return 0;

    g_back_dc = CreateCompatibleDC(screen);
    g_cur_dc = CreateCompatibleDC(screen);
    if (!g_back_dc || !g_cur_dc) {
        ReleaseDC(hwnd, screen);
        return 0;
    }

    BITMAPINFO bmi;
    volatile uint8_t *z = (volatile uint8_t *)&bmi;
    for (unsigned i = 0; i < sizeof(bmi); i++) z[i] = 0;
    bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bmi.bmiHeader.biWidth = SCREEN_W;
    bmi.bmiHeader.biHeight = -SCREEN_H; /* top-down */
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;

    void *bits = (void *)0;
    HBITMAP bmp = CreateDIBSection(g_back_dc, &bmi, DIB_RGB_COLORS, &bits, (HANDLE)0, 0);
    if (!bmp || !bits) {
        ReleaseDC(hwnd, screen);
        return 0;
    }
    g_back = (uint32_t *)bits;
    SelectObject(g_back_dc, bmp);

    void *wbits = (void *)0;
    HBITMAP wbmp = CreateDIBSection(g_back_dc, &bmi, DIB_RGB_COLORS, &wbits, (HANDLE)0, 0);
    if (wbmp && wbits) {
        g_wall = (uint32_t *)wbits;
        draw_wallpaper_to(g_wall);
    }

    bmi.bmiHeader.biWidth = 16;
    bmi.bmiHeader.biHeight = -16;
    void *cbits = (void *)0;
    HBITMAP cbmp = CreateDIBSection(g_cur_dc, &bmi, DIB_RGB_COLORS, &cbits, (HANDLE)0, 0);
    if (!cbmp || !cbits) {
        ReleaseDC(hwnd, screen);
        return 0;
    }
    g_cur = (uint32_t *)cbits;
    SelectObject(g_cur_dc, cbmp);

    ReleaseDC(hwnd, screen);
    return 1;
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
    wc.hbrBackground = CreateSolidBrush(RGB(10, 20, 46));
    wc.lpszClassName = "topbar";

    if (!RegisterClassExA(&wc)) {
        write_str("[TEST:win32-desktop] FAIL (RegisterClassExA)\n");
        ExitProcess(1);
    }

    HWND hwnd = CreateWindowExA(
        0, "topbar", "roket Win11 Desktop", WS_POPUP | WS_VISIBLE,
        0, 0, SCREEN_W, SCREEN_H, (HWND)0, (HMENU)0, (HINSTANCE)0, (void *)0
    );
    if (!hwnd || !init_backbuffers(hwnd)) {
        write_str("[TEST:win32-desktop] FAIL (init)\n");
        ExitProcess(2);
    }
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    render_scene();
    present_full(hwnd);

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
            if (msg.message == 0x0012u) { g_done = 1; break; }
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
        if (g_test_mode) {
            write_str("[TEST:win32-desktop] PASS (topbar.exe+ws-popup+taskbar+start-menu+clock)\n");
            DestroyWindow(hwnd);
            ExitProcess(0);
        }
        if (!g_done && g_cursor_dirty) {
            restore_under_cursor(hwnd, g_prev_mx, g_prev_my);
            draw_cursor_to_screen(hwnd, g_mx, g_my);
            g_prev_mx = g_mx;
            g_prev_my = g_my;
            g_cursor_dirty = 0;
        }
        uint64_t now_sec = GetTickCount64() / 1000;
        if (!g_done && now_sec != g_last_sec) {
            g_last_sec = now_sec;
            update_clock_only(hwnd, now_sec);
        }
        if (!had) {
            Sleep(4);
        }
    }
    if (!g_test_mode) {
        SetConsoleMode(h_in, 7);
    }
    ExitProcess(0);
}
