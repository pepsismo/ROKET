---
trigger: always_on
description: Reglas de Rust bare-metal (#![no_std], #![no_main], prohibición de unwrap/expect en rutas críticas, SAFETY invariants y verificación #[repr(C)]).
---

# Reglas de Rust Bare-Metal (`x86_64`)

## 1. Entorno `no_std` / `no_main`
- Todo el núcleo y sus bibliotecas bare-metal deben compilar bajo `#![no_std]` y `#![no_main]` para el target `x86_64-unknown-none`.
- No asumir disponibilidad de `std`, unwinding ni asignación dinámica antes de inicializar el heap del núcleo.

## 2. Manejo de errores en rutas críticas
- **Prohibido** usar `.unwrap()`, `.expect()`, `panic!()` o indexación sin comprobación de límites en:
  - manejadores de interrupción y excepciones (IDT/ISR);
  - rutas de despacho y ejecución de syscalls;
  - cualquier código que parsee cabeceras binarias (`ELF`, `PE32+`, `Mach-O`) o manipule punteros/buffers de espacio de usuario.
- Retornar siempre `Result<T, KernelError>` (o códigos de error tipados) y validar rangos/alineación antes de desreferenciar memoria de usuario mediante `copy_from_user` / `copy_to_user`.

## 3. Disciplina de `unsafe`
- Todo bloque `unsafe { ... }` y toda función `unsafe fn` requiere un comentario `// SAFETY:` inmediatamente anterior explicando el invariante exacto que garantiza la ausencia de UB (alineación, validez de puntero, exclusividad de alias, privilegio CPL0, estado de interrupciones).
- Mantener los bloques `unsafe` lo más acotados posible y encapsulados en abstracciones seguras.

## 4. Layout de hardware y ABI externa
- Toda estructura compartida con hardware (descriptores GDT/IDT/TSS, tablas de páginas, colas VirtIO, registros MMIO) o ABI externa (`ELF`, `PE32+`, `TEB`/`PEB`, `Mach-O`, structs de syscalls) debe llevar `#[repr(C)]`.
- Usar `#[repr(C, packed)]` **solo** cuando el protocolo de hardware o ABI exija explícitamente ausencia de padding; nunca tomar referencias (`&T` / `&mut T`) a campos de structs `packed` (usar `ptr::read_unaligned` / `ptr::write_unaligned` o copias por valor).
- Toda estructura con layout fijo de hardware o ABI debe incluir verificaciones en tiempo de compilación (`const_assert`) o tests de `core::mem::size_of` y `core::mem::offset_of!`.
