# Especificación: Compositor Gráfico Neutro y Cursor de Ratón en Vivo

## 1. Objetivo
Añadir un **compositor gráfico neutro** en `kernel/src/drivers/compositor.rs` sobre `VirtIO-gpu` con superficies backbuffered ordenadas por z-order, cursor de ratón `12×18` con guardado/restauración de píxeles bajo el cursor, hit-testing (`TitleBar`, `CloseButton`, `Client`), arrastre de ventanas, y conexión directa con `subsystems/windows/src/window.rs`.

## 2. Arquitectura (`kernel/src/drivers/compositor.rs`)
- `MAX_SURFACES = 8`, cada `Surface` posee:
  - `id: u32`, `x: i32`, `y: i32`, `w: u32`, `h: u32`
  - `visible: bool`, `z_order: u32`, `close_requested: bool`
  - `title: [u8; 64]`, `title_len: usize`
  - `pixels: Vec<u32>` (backbuffer `0x00RRGGBB` por superficie)
- **Cursor software `12×18`**: flecha clásica con contorno negro y relleno blanco; guarda y restaura el rectángulo subyacente (`read_rect`/`blit_rect`) y flushea únicamente las líneas afectadas (`virtio_gpu::flush_lines`).
- **Hit-testing y eventos de ratón**:
  - `hit_test(x, y) -> Option<(u32, HitRegion)>` (`TitleBar`, `CloseButton`, `Client`) buscando en orden `z_order` descendente.
  - `on_mouse_update(x, y, buttons)`: eleva ventanas clickeadas, gestiona arrastre desde `TitleBar` y marca `close_requested = true` al presionar `CloseButton`.
- **Integración Win32 (`subsystems/windows/`)**:
  - `WindowRecord` almacena `surface_id: u32`.
  - `CreateWindowExA` crea una superficie en el compositor; `DestroyWindow` la destruye; `FillRect` / `TextOutA` sobre un `HDC` de ventana pintan en la superficie correspondiente; `take_surface_close_request(surface_id)` dispara `WM_CLOSE`.

## 3. Verificación
- `[TEST:compositor] PASS (surfaces+zorder+cursor+hittest+drag+close)` tras probar 2 superficies superpuestas, z-order, raise, drag, clic en botón de cierre, renderizado de cursor y limpieza total (restaurando la consola).
