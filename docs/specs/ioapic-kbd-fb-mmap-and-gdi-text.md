# Especificación: Teclado PS/2 por IOAPIC (`IRQ1`), `mmap` de `/dev/fb0` y Texto Win32 (`gdi32!TextOutA`)

## 1. Fuentes de referencia verificadas
- **Linux (`../refs/linux`)**:
  - `arch/x86/kvm/ioapic.h`: `IOAPIC_DEFAULT_BASE_ADDRESS = 0xFEC0_0000`, `IOAPIC_REG_SELECT = 0x00`, `IOAPIC_REG_WINDOW = 0x10`, `IOAPIC_REG_VERSION = 0x01`, `IOAPIC_FIXED = 0x0`, `IOAPIC_EDGE_TRIG = 0`, `union kvm_ioapic_redirect_entry` (registros `0x10 + 2 * pin` y `0x10 + 2 * pin + 1`).
  - `include/uapi/linux/fb.h` + verificación ABI GCC `x86_64-linux-gnu`:
    - `FBIOGET_VSCREENINFO = 0x4600`, `FBIOGET_FSCREENINFO = 0x4602`, `FBIOPAN_DISPLAY = 0x4606`, `FBIO_WAITFORVSYNC = 0x4004_4620`.
    - `FB_TYPE_PACKED_PIXELS = 0`, `FB_VISUAL_TRUECOLOR = 2`.
    - `struct fb_fix_screeninfo`: `sizeof == 80` bytes en LP64 `x86_64` (`id@0`, `smem_start@16`, `smem_len@24`, `type@28`, `visual@36`, `xpanstep@40`, `line_length@48`, `mmio_start@56`, `mmio_len@64`, `accel@68`, `capabilities@72`).
- **Wine (`../refs/wine`)**:
  - `dlls/gdi32/dc.c` (líneas 889–930):
    - `COLORREF WINAPI SetTextColor(HDC hdc, COLORREF color)` -> retorna `COLORREF` previo o `CLR_INVALID` (`0xFFFF_FFFF`).
    - `COLORREF WINAPI SetBkColor(HDC hdc, COLORREF color)` -> retorna `COLORREF` previo o `CLR_INVALID`.
    - `INT WINAPI SetBkMode(HDC hdc, INT mode)` -> acepta `TRANSPARENT = 1` y `OPAQUE = 2`; retorna modo previo o `0` fijando `SetLastError(ERROR_INVALID_PARAMETER = 87)` si está fuera de `1..=2`.
  - `dlls/gdi32/text.c` (línea 1061):
    - `BOOL WINAPI TextOutA(HDC hdc, INT x, INT y, LPCSTR str, INT count)` -> retorna `TRUE (1)` o `FALSE (0)`.

---

## 2. Arquitectura neutra del núcleo (`kernel/`)

### 2.1 Controlador `IOAPIC` + `IRQ1` PS/2 (`kernel/src/arch/x86_64/ioapic.rs`, `idt.rs`, `drivers/keyboard.rs`)
- Mapeo MMIO UC (`PRESENT | WRITABLE | WRITE_THROUGH | NO_CACHE | NO_EXECUTE`) de `0xFEC0_0000` en `0xFFFF_A000_0000_1000`.
- Lectura de `IOAPICVER` (`reg 0x01`): validación de `max_redir_entry >= 1`.
- Enrutamiento de pin/GSI `1` (i8042 PS/2 teclado, *edge-triggered*, *active-high*, *fixed delivery*) hacia `KEYBOARD_VECTOR = 33` con destino físico `lapic_id`:
  1. Escribir primero `reg_low` con bit `16` (`MASKED = 1`) para evitar disparos parciales.
  2. Escribir `reg_high = (lapic_id << 24)`.
  3. Escribir `reg_low = 33` (desenmascarado).
- Inicialización i8042 (`keyboard::enable_ps2_irq()`):
  - Drenar bytes residuales de OVMF en `0x60` y activar bit `0` (*Port 1 IRQ1*) + bit `6` (*Scancode Set 1 translation*) en el *Controller Configuration Byte* (`0x20`/`0x60`).
- `irq_stub_keyboard` (vector `33`) en `idt.rs`:
  - `keyboard::on_irq()` lee los scancodes disponibles (`STATUS_OBF && !STATUS_AUX`) hacia un anillo estático libre de heap (`SCANCODE_RING` de 256 bytes protegido por `SpinLock::lock_irqsave()`), incrementa `KEYBOARD_IRQS`, envía `apic::eoi()` y el camino `try_read_byte()` / `has_input()` consume primero del anillo IRQ.

### 2.2 Mapeo `mmap` zero-copy de `/dev/fb0` (`kernel/src/mm/paging.rs`, `vma.rs`, `object/mod.rs`, `fs/mod.rs`)
- Bit software PTE `PageFlags::BORROWED_FRAME = Self(1 << 9)` (bit arquitectónico disponible para el SO en entradas PTE `x86_64`):
  - Preservado en `protect_page`.
  - Compartido (`src_frame` mapeado directamente sin copia) en `clone_user_pml4` (`fork`).
  - Excluido de `frame::dealloc_frame` en `destroy_user_pml4` y en `AddressSpace::{unmap, unmap_overlapping}`.
- Primitivas neutras en `KernelObject`:
  - `device_frames(&self, page_offset: usize, page_count: usize) -> Option<Vec<PhysAddr>>`
  - `sync_device(&self) -> Result<(), KernelError>`
- `FramebufferObject` (`/dev/fb0`) implementa `read`, `pread`, `write`, `pwrite`, `is_writable_file() -> true`, `device_frames()` (retornando los frames físicos del recurso 2D de `VirtIO-gpu`) y `sync_device()` (ejecutando `virtio_gpu::flush_all()`).
- `VmaBacking::DeviceMmio(Option<Arc<dyn KernelObject>>)` sincroniza automáticamente el scanout en `msync`, `munmap` y salida del proceso (`flush_all_shared`).

### 2.3 Primitiva gráfica neutra de texto (`drivers::virtio_gpu::draw_text_and_flush`)
- `virtio_gpu::draw_text_and_flush(x: u32, y: u32, glyphs_ascii: &[u8], fg_rgb: u32, bg_rgb: Option<u32>)`:
  - Usa la tabla de glifos 8x8 ASCII (`0x20..=0x7E`, MSB-first) compartida con `fb_console`, soportando modo transparente (`bg_rgb = None`) y opaco (`bg_rgb = Some(rgb)`), con clipping por píxel y un único `transfer_and_flush_lines` para la banda vertical afectada.

---

## 3. Traducción en personalidades (`subsystems/`)
- **Linux (`subsystems/linux/`)**:
  - `FbFixScreenInfo` (`#[repr(C)]`, 80 bytes verificados con `const_assert` de `size_of` y `offset_of!`).
  - `sys_ioctl`: añade `FBIOGET_FSCREENINFO (0x4602)`, `FBIOPAN_DISPLAY (0x4606)` y `FBIO_WAITFORVSYNC (0x4004_4620)` (que invocan `ops.flush_display()`).
  - `sys_mmap` + `LinuxSyscallHost::map_file`: cuando `shared == true` y `obj.device_frames(...)` retorna `Some(frames)`, mapea directamente las páginas físicas con `PageFlags::BORROWED_FRAME`.
- **Windows (`subsystems/windows/`)**:
  - Atributos de DC por proceso en `PEB` (`[peb + 0x1D0] = text_color` init `0x0000_0000`, `[peb + 0x1D4] = bk_color` init `0x00FF_FFFF`, `[peb + 0x1D8] = bk_mode` init `2` `OPAQUE`).
  - `gdi32.dll` exporta `SetTextColor` (`SSN 0x1002`), `SetBkColor` (`SSN 0x1003`), `SetBkMode` (`SSN 0x1004`) y `TextOutA` (`SSN 0x1005`).
