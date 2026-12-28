# Especificación: Heap Dinámico Auto-Expandible del Núcleo y `fork()` Copy-on-Write (CoW)

## 1. Objetivo
1. Permitir que el asignador global del núcleo (`KERNEL_HEAP`) crezca bajo demanda desde `4 MiB` iniciales hasta `64 MiB` sin invalidar ni desincronizar tablas de páginas entre procesos de usuario.
2. Reemplazar la copia ansiosa de marcos físicos en `fork()` (`paging::clone_user_pml4`) por **Copy-on-Write (CoW)** con conteo de referencias físico por marco (`u16`), manteniendo aislamiento estricto `W^X` y compatibilidad con `MAP_SHARED`, `/dev/fb0` (`BORROWED_FRAME`), `mprotect`, `uaccess` y `futex`.

## 2. Fuentes de referencia verificadas
- Intel SDM Vol. 3A §4.5 (*4-Level Paging*):
  - Bits `9..=11` de PTE de 4 KiB están arquitectónicamente ignorados por la MMU y disponibles para software del SO.
  - `#PF` (`vector 14`) `error_code` en escritura CPL3 sobre página presente de solo lectura: `P=1 (bit 0) | W=1 (bit 1) | U=1 (bit 2) | R=0 (bit 3) | I=0 (bit 4)` (`(err & 0b11111) == 0b00111`).
- Linux `mm/memory.c` (`do_wp_page`, `copy_present_pte`):
  - Reutilización in-place cuando `refcount == 1`; asignación + copia de 4 KiB + decremento de referencia cuando `refcount > 1`.

## 3. Diseño del Heap Dinámico (`kernel/src/mm/heap.rs`)
- Región virtual dedicada:
  - `HEAP_START = 0xFFFF_B000_0000_0000` (índice `L4 = 352`, `L3 = 0`).
  - `HEAP_SIZE = 4 MiB` iniciales (`1024` páginas mapeadas en `heap::init()`).
  - `HEAP_MAX_SIZE = 64 MiB`, incremento mínimo `HEAP_GROW_MIN = 256 KiB` alineado a `4 KiB`.
- **Invariante multi-`CR3`**:
  - `heap::init()` se ejecuta en el arranque antes de `create_user_pml4()`, materializando la entrada `PML4[352]` (tabla `L3` física).
  - Todo `create_user_pml4()` copia `PML4[256..512]`, por lo que todos los espacios de direcciones comparten la misma tabla `L3` física para `[0xFFFF_B000_0000_0000, +512 GiB)`. Cualquier expansión dentro de `64 MiB` actualiza tablas `L2`/`L1` colgadas de esa `L3` compartida y es visible inmediatamente en todos los `CR3`.
- **Orden de locks**:
  - `KERNEL_HEAP` (`lock_irqsave`) -> `FRAME_ALLOCATOR` (`lock_irqsave`) / `PAGING_LOCK` (`lock_irqsave`). Ni `frame.rs` ni `paging.rs` invocan al heap global, garantizando ausencia de ciclos.

## 4. Conteo de referencias físico y PTEs CoW (`frame.rs`, `paging.rs`)
- `BitmapFrameAllocator` reserva en el arranque, contiguo al bitmap físico en HHDM, un arreglo `refcounts: [u16; total_frames]` (~`2` bytes por marco de `4 KiB`, `< 512 KiB` para `1 GiB` de RAM).
- Operaciones bajo `FRAME_ALLOCATOR.lock_irqsave()`:
  - `alloc_frame()` -> marca bit ocupado e inicializa `refcounts[idx] = 1`.
  - `inc_frame_ref(phys)` -> incrementa `refcounts[idx]` (`>= 1`, error `OutOfMemory` si `u16::MAX`).
  - `frame_refcount(phys)` -> lee `refcounts[idx]`.
  - `dealloc_frame(phys)` -> si `refcounts[idx] > 1`, decrementa a `rc - 1` sin liberar el bit en el bitmap; cuando `1 -> 0`, pone `refcounts[idx] = 0` y libera el marco al bitmap.
- Bits software en `PageFlags`:
  - `BORROWED_FRAME = 1 << 9`: MMIO / framebuffer prestado (no refcounted, no CoW).
  - `COW = 1 << 10`: página privada compartida en modo Copy-on-Write (`PRESENT | USER`, sin `WRITABLE`).
  - `SHARED_FRAME = 1 << 11`: página `MAP_SHARED` (`FileShared`) que debe conservar `WRITABLE` compartido a través de `fork()` incrementando `refcount`.
- Interacción con `mprotect` (`paging::protect_page`):
  - Si `new_flags` solicita `WRITABLE` sobre un marco privado con `frame_refcount(phys) > 1`, se sustituye `WRITABLE` por `COW` para evitar corromper páginas compartidas de solo lectura tras `fork() + mprotect(PROT_WRITE)`.
  - Si `new_flags` no incluye `WRITABLE`, se limpia `COW` para que escrituras posteriores generen `#PF` real (`SIGSEGV`).
- Rutas que resuelven `COW` (`resolve_cow_fault_in` / `resolve_cow_fault`):
  1. Excepción `#PF` en Ring 3 con `(error_code & 0b11111) == 0b00111`.
  2. `uaccess::validate_user_range(..., require_writable = true)`.
  3. Escrituras directas HHDM sobre `child_pml4` (`CLONE_CHILD_SETTID`, `Pml4ImageMemory::write_u64`) y `sync::wait::resolve_user_phys_key` (`futex`).
