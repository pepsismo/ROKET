---
description: Implementar una nueva syscall end-to-end siguiendo el flujo obligatorio: spec -> primitiva en kernel -> wrapper en subsystem -> binario de prueba -> verificación en QEMU.
---

# Workflow: `/add-syscall`

Activar las skills `re-to-spec-workflow` y `multi-abi-personality` (más `windows-pe-nt-abi` si es Windows) y seguir los pasos en orden estricto.

## Pasos

1. **Especificación verificada (`docs/specs/`)**:
   - Consultar la referencia local en `../refs/` (Linux, Wine/ReactOS o XNU/Darling) o salida de Ghidra.
   - Crear `docs/specs/<os>-<syscall>.md` con: número de syscall, convención de registros/stack, structs `#[repr(C)]` y offsets, flags soportados, códigos de retorno/error y casos borde de punteros de usuario.

2. **Primitiva neutra en `kernel/` (solo si no existe)**:
   - Agregar o extender la primitiva agnóstica de ABI en `kernel/` (sin importar tipos ni constantes de Linux/Windows/macOS).
   - Respetar `#![no_std]`, cero `.unwrap()`/`.expect()`, `// SAFETY:` en cada `unsafe` y uso obligatorio de `copy_from_user` / `copy_to_user`.

3. **Wrapper de personalidad en `subsystems/<os>/`**:
   - Definir las structs ABI con `#[repr(C)]` + verificaciones de `size_of` y `offset_of!`.
   - Implementar el handler en la tabla de syscalls del subsistema traduciendo argumentos -> primitiva de `kernel/` -> retorno/error de la ABI (`-errno`, `NTSTATUS` o `errno + CF=1`).

4. **Binario mínimo de prueba en `userland/tests/<os>/`**:
   - Crear o ampliar un test mínimo (C/Rust/ASM; para Windows usar `x86_64-w64-mingw32-gcc`) que ejercite el camino feliz y al menos un caso de error (ej. puntero inválido o handle inválido) e imprima un marcador determinístico `[TEST:<os>-<syscall>] PASS`.

5. **Verificación en QEMU**:
   - Ejecutar `/boot-check` y confirmar el marcador `[TEST:<os>-<syscall>] PASS` en la salida serial sin panics ni excepciones inesperadas.
