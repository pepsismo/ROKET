# Win32 GDI 2D Primitives & Wayland Surface Bridge (`docs/specs/win32-gdi2d-and-wayland-bridge.md`)

Status: **Implemented / Verified** (Phase 1 of Windows personality roadmap).

## 1. Neutral `/dev/roket-surfaces` Bridge Protocol

`kernel/src/drivers/compositor.rs` exposes `SurfacesBridgeObject` at `/dev/roket-surfaces` with zero Windows/Wayland ABI coupling:

- **`read` / `pread(0)`** returns a packed little-endian snapshot of all visible surfaces sorted by ascending `z_order`:
  - Header: `count: u32` (4 bytes)
  - For each surface:
    - `id: u32`, `x: i32`, `y: i32`, `w: u32`, `h: u32`, `z_order: u32` (24 bytes)
    - `pixels: [u32; w * h]` (`XRGB8888`, `w * h * 4` bytes)
- **`write`** accepts a 16-byte neutral command `[kind: u32, arg: u32, x: i32, y: i32]`:
  - `kind = 1`: pointer update `(x, y, buttons = arg as u8)` updating raise/drag/close state without drawing the kernel software cursor overlay.
  - `kind = 2`: request close (`close_requested = true`) on surface `id = arg`.

## 2. Tagged GDI Handles (`subsystems/windows/src/window.rs`)

| Prefix | Kind | Encoding |
| --- | --- | --- |
| `0x0001_0001` | Screen DC | Fixed |
| `0x0002_0000` | `HWND` | `prefix \| slot` |
| `0x0003_0000` | Window `HDC` | `prefix \| slot` |
| `0x0004_0000` | Memory `HDC` | `prefix \| slot` |
| `0x8000_0000` | Solid `HBRUSH` | `prefix \| (rgb & 0x00FF_FFFF)` |
| `0x8100_0000` | Solid `HPEN` | `prefix \| (rgb & 0x00FF_FFFF)` |
| `0x8200_0000` | Null `HPEN` / `HBRUSH` | `0x8200_0000` (pen), `0x8200_0001` (brush) |
| `0x8400_0000` | DIB `HBITMAP` | `prefix \| slot` |

Note: `COLORREF` is `0x00BBGGRR`; internal `XRGB8888` is `0x00RRGGBB` (R/B swapped by helper `colorref_to_rgb`).

## 3. New Win32k SSNs & Stub Offsets

| Export | DLL | SSN | Stub Offset |
| --- | --- | --- | --- |
| `CreatePen` | `gdi32.dll` | `0x1092` | `0xC00` |
| `SelectObject` | `gdi32.dll` | `0x1093` | `0xC10` |
| `GetStockObject` | `gdi32.dll` | `0x1094` | `0xC20` |
| `MoveToEx` | `gdi32.dll` | `0x1095` | `0xC30` |
| `LineTo` | `gdi32.dll` | `0x1096` | `0xC40` |
| `Rectangle` | `gdi32.dll` | `0x1097` | `0xC50` |
| `SetPixel` | `gdi32.dll` | `0x1098` | `0xC60` |
| `CreateCompatibleDC` | `gdi32.dll` | `0x1099` | `0xC70` |
| `DeleteDC` | `gdi32.dll` | `0x109A` | `0xC80` |
| `CreateDIBSection` | `gdi32.dll` | `0x109B` | `0xC90` |
| `BitBlt` | `gdi32.dll` | `0x109C` | `0xCA0` |
| `DrawTextA` | `user32.dll` | `0x109D` | `0xCB0` |

## 4. `BITMAPINFOHEADER` Layout (40 bytes)

| Offset | Field | Type |
| --- | --- | --- |
| `0` | `biSize` | `u32` (40) |
| `4` | `biWidth` | `i32` |
| `8` | `biHeight` | `i32` (negative = top-down, positive = bottom-up) |
| `12` | `biPlanes` | `u16` |
| `14` | `biBitCount` | `u16` (32) |
| `16` | `biCompression` | `u32` (`BI_RGB = 0`) |
| `20` | `biSizeImage` | `u32` |
