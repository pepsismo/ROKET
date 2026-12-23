# Especificación: Gráficos desde espacio de usuario (Linux `/dev/fb0` + Windows `user32`/`gdi32`)

## Referencias verificadas
- `/home/pep/Projects/refs/linux/include/uapi/linux/fb.h`:
  - `FBIOGET_VSCREENINFO = 0x4600`
  - `struct fb_var_screeninfo` (160 bytes = 40 x `u32`):
    - offset `0`: `xres` (`u32`)
    - offset `4`: `yres` (`u32`)
    - offset `8`: `xres_virtual` (`u32`)
    - offset `12`: `yres_virtual` (`u32`)
    - offset `24`: `bits_per_pixel` (`u32` = 32, formato `BGRX8888`)
- `/home/pep/Projects/refs/wine/include/windef.h`:
  - `struct RECT` (16 bytes): `left: i32, top: i32, right: i32, bottom: i32`
  - `COLORREF`: `0x00BBGGRR` (`R = c & 0xFF`, `G = (c >> 8) & 0xFF`, `B = (c >> 16) & 0xFF`)

## 1. Primitivas neutras en `kernel/`
- `drivers::virtio_gpu::dimensions() -> Option<(u32, u32)>`
- `drivers::virtio_gpu::write_pixels_at(byte_offset: usize, data: &[u8]) -> Result<usize, KernelError>`
- `drivers::virtio_gpu::draw_rect_and_flush(x: u32, y: u32, w: u32, h: u32, rgb: u32) -> Result<(), KernelError>`
- `fs::FramebufferObject` (`KernelObject` neutro montado en `/dev/fb0`, soporta `write`, `seek`, `meta`).

## 2. Personalidad Linux (`subsystems/linux/`)
- Abrir `/dev/fb0` con `openat(AT_FDCWD, "/dev/fb0", O_RDWR)`.
- `ioctl(fd, FBIOGET_VSCREENINFO (0x4600), &fb_var_screeninfo)` rellena `xres`, `yres`, `xres_virtual`, `yres_virtual`, `bits_per_pixel = 32`.
- `lseek` + `write` escribe píxeles `0x00RRGGBB` directamente al framebuffer y hace flush al scanout `virtio-gpu`.

## 3. Personalidad Windows (`subsystems/windows/`)
- Stubs Ring 3 en `user32.dll` y `gdi32.dll`:
  - `user32.dll`:
    - `GetDC(HWND hWnd) -> HDC` (devuelve handle de pantalla `0x0001_0001`)
    - `ReleaseDC(HWND hWnd, HDC hDC) -> int` (devuelve `1`)
    - `FillRect(HDC hDC, const RECT *lprc, HBRUSH hbr) -> int` (invoca win32k syscall `0x1001` -> `SyscallHost::draw_rect`)
  - `gdi32.dll`:
    - `CreateSolidBrush(COLORREF color) -> HBRUSH` (codifica el color en un handle tagged `0x8000_0000 | (color & 0x00FF_FFFF)`)
    - `DeleteObject(HGDIOBJ ho) -> BOOL` (devuelve `1`)
