---
name: rust-baremetal-kernel
description: >-
  Use when implementing or modifying bare-metal x86_64 Rust code under kernel/
  (#![no_std], #![no_main], target x86_64-unknown-none), including GDT/IDT/TSS,
  4-level PML4 paging, physical/heap allocators, safe user-pointer transfers
  (copy_from_user/copy_to_user), and unsafe/repr(C) invariants.
---

# Rust Bare-Metal Kernel (`x86_64-unknown-none`)

Guía operativa para código bare-metal dentro de `kernel/`.

## 1. Compilación y target `x86_64-unknown-none`
- Toolchain requerida: `nightly` con `rust-src` y `llvm-tools`, más target `x86_64-unknown-none`.
- Flags críticos de compilación (en `.cargo/config.toml` o target spec):
  - `-C relocation-model=static` (o `pie`/`kernel` según mapa de memoria higher-half).
  - `-C code-model=kernel` cuando el núcleo vive en el higher-half (`>= 0xFFFF_FFFF_8000_0000`).
  - Deshabilitar red-zone (`-C target-feature=-red-zone` o target `x86_64-unknown-none`, que ya la deshabilita) y SSE/AVX en código del núcleo salvo que se salve/restaure estado FPU/XSAVE en cambios de contexto.
- Comandos útiles de verificación:
  ```bash
  cargo build --target x86_64-unknown-none -p roket-kernel
  llvm-objdump -h target/x86_64-unknown-none/debug/roket-kernel
  llvm-nm --demangle target/x86_64-unknown-none/debug/roket-kernel | head -n 40
  ```

## 2. GDT, IDT y TSS (`x86_64`)
- **GDT mínima** (orden compatible con `SYSCALL`/`SYSRET`):
  1. Null (`0x00`)
  2. Kernel Code 64-bit (`0x08`, `L=1, D=0, DPL=0`)
  3. Kernel Data (`0x10`, `DPL=0`)
  4. User Data (`0x18 | 3`, `DPL=3`) — *antes* de User Code para cumplir `STAR` de `SYSRET`
  5. User Code 64-bit (`0x20 | 3`, `DPL=3`)
  6. TSS 64-bit (descriptor de 16 bytes, dos entradas GDT)
- **TSS**:
  - Configurar `RSP0` al stack de núcleo del hilo activo en cada cambio de contexto.
  - Configurar **IST** dedicada al menos para `#DF` (Double Fault, vector 8) y `#NMI` (vector 2), evitando *triple fault* por desbordamiento de stack del kernel.
- **IDT**:
  - Instalar manejadores para excepciones `0..31` (en especial `#UD`, `#DF`, `#GP`, `#PF`) antes de habilitar interrupciones (`sti`).
  - En manejadores de excepción/interrupción: prohibido asignar heap, tomar locks no-IRQ-safe o invocar `.unwrap()`.

## 3. Paginación de 4 niveles (PML4)
- Estructura: `PML4 (L4) -> PDPT (L3) -> PD (L2) -> PT (L1)`, páginas de 4 KiB (`0x1000`), direcciones canónicas de 48 bits (`[0x0000_0000_0000_0000 .. 0x0000_7FFF_FFFF_FFFF]` usuario, `[0xFFFF_8000_0000_0000 .. 0xFFFF_FFFF_FFFF_FFFF]` núcleo).
- Al modificar PTEs existentes: ejecutar `invlpg` para la dirección virtual afectada (o recargar `CR3` en cambios globales).
- Aplicar principio de **W^X** (Write XOR Execute): jamás mapear páginas simultáneamente `WRITABLE` y sin `NO_EXECUTE` (`NX`), salvo requisito explícito de JIT en espacio de usuario.
- Al mapear memoria física (HHDM de Limine), encapsular la traducción `PhysAddr -> VirtAddr` en una función centralizada; nunca sumar offsets mágicos dispersos.

## 4. Allocators (físico y heap)
- **Frame allocator físico**: inicializar a partir del mapa de memoria del bootloader (solo regiones `USABLE`), protegiendo regiones del kernel, initrd y tablas de páginas activas.
- **Heap del núcleo**: usar `#[global_allocator]` sobre una región virtual dedicada del higher-half con páginas mapeadas bajo demanda o pre-mapeadas; definir `#[alloc_error_handler]` que registre por `COM1` y detenga el núcleo limpiamente.

## 5. Punteros de espacio de usuario (`copy_from_user` / `copy_to_user`)
- **Nunca** desreferenciar directamente un puntero proveniente de espacio de usuario ni convertirlo a `&[u8]` / `&mut T` sin copia validada (evita TOCTOU y fallos de página no manejados).
- Checklist obligatorio antes de leer/escribir memoria de usuario:
  - [ ] Verificar que `ptr != 0` y que `ptr.checked_add(len)` no desborda `usize`.
  - [ ] Verificar que `[ptr, ptr + len)` permanece estrictamente por debajo de `USER_MAX_ADDR` (`0x0000_7FFF_FFFF_FFFF`).
  - [ ] Validar alineación solo si se requiere un tipo alineado; preferir lectura byte-a-byte o `read_unaligned`.
  - [ ] Si SMAP está habilitado, usar `stac`/`clac` únicamente dentro de la rutina de copia protegida con entrada en tabla de *exception fixup* para que un `#PF` en user-ptr devuelva `Err(KernelError::Fault)` en lugar de panic.

## 6. Reglas de `unsafe` y `#[repr(C)]`
- Todo bloque `unsafe` lleva `// SAFETY:` describiendo exactamente el invariante (dirección canónica, alineación, no-aliasing, CPL0, interrupciones enmascaradas).
- Toda struct de hardware (`GdtEntry`, `IdtEntry`, `Tss64`, `PageTableEntry`, descriptores `VirtIO`) lleva `#[repr(C)]` y aserciones estáticas:
  ```rust
  const _: () = assert!(core::mem::size_of::<Tss64>() == 104);
  ```
- Prohibido tomar `&self.field` en structs `#[repr(C, packed)]`; usar `core::ptr::addr_of!(self.field)` + `read_unaligned`.

## Checklist previo a finalizar cambios en `kernel/`
- [ ] Cero imports de `subsystems/` ni tipos específicos de Linux/Windows/macOS.
- [ ] Cero `.unwrap()` / `.expect()` en ISR, excepciones, syscalls o validación de punteros de usuario.
- [ ] Todos los `unsafe` documentados con `// SAFETY:`.
- [ ] Verificado `size_of` y `offset_of!` en structs de hardware.
- [ ] Probado en QEMU headless con marcador serial determinístico.
