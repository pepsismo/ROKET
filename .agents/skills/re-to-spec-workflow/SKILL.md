---
name: re-to-spec-workflow
description: >-
  Use before implementing any Linux, Windows (NT/PE), or macOS (Mach-O/Darwin)
  syscall, ABI struct, or binary loader feature. Guides consulting local
  reference repos (Wine, ReactOS, Linux, Darling, XNU) or Ghidra output,
  writing a verified spec in docs/specs/, and only then implementing and testing.
---

# Flujo de Ingeniería Inversa a Especificación (`RE -> Spec -> Code`)

Flujo obligatorio antes de escribir código en `subsystems/{linux,windows,macos}/`. Evita implementaciones basadas en memoria o suposiciones de ABI.

## Paso 1: Consultar fuentes primarias locales (`../refs/` o Ghidra)
Buscar la definición exacta en los clones locales de referencia (ver `docs/setup-local.md`):

| Personalidad | Repositorio local (`../refs/`) | Qué buscar |
| :--- | :--- | :--- |
| **Linux** | `../refs/linux` | `arch/x86/entry/syscalls/syscall_64.tbl`, `include/uapi/`, `fs/`, `mm/` |
| **Windows (NT)** | `../refs/wine`, `../refs/reactos` | `dlls/ntdll/`, `include/winternl.h`, `sdk/include/ndk/`, `ntoskrnl/` |
| **macOS (XNU)** | `../refs/xnu`, `../refs/darling` | `bsd/kern/syscalls.master`, `osfmk/mach/`, `src/external/lkm/` |

Ejemplos de búsqueda rápida con `rg`:
```bash
# Número de syscall Linux x86_64
rg -n '\bwrite\b' ../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl

# Firma NT y structs en Wine / ReactOS
rg -n 'NtAllocateVirtualMemory' ../refs/wine/include ../refs/wine/dlls/ntdll
rg -n 'struct _TEB' ../refs/reactos/sdk/include/ndk

# Número de syscall BSD en XNU
rg -n '\bwrite\b' ../refs/xnu/bsd/kern/syscalls.master
```
Si un comportamiento no está documentado en fuentes open source (p. ej. detalle de un binario PE/Mach-O concreto), analizar el binario en **Ghidra** (o `rizin`/`llvm-objdump`) y registrar la dirección/función de referencia y el pseudocódigo relevante.

## Paso 2: Redactar la especificación en `docs/specs/`
Crear `docs/specs/<os>-<tema>.md` (p. ej. `docs/specs/windows-nt-write-file.md`) con **todas** las secciones siguientes:
1. **Referencias verificadas**: ruta de archivo y símbolo/línea en `../refs/` (o salida de Ghidra).
2. **Número de syscall y convención de llamada**:
   - Número exacto (`RAX`) y clase (en macOS incluir prefijo `0x2000000` / `0x1000000`).
   - Registro/offset de stack de cada parámetro (incluyendo *shadow space* en Win64).
3. **Estructuras ABI**:
   - Definición exacta de campos, tipos, tamaño total y offsets críticos verificados (`size_of`, `offset_of!`).
4. **Semántica, flags y valores de retorno**:
   - Comportamiento normal y flags soportados en esta fase vs flags explícitamente no soportados (que deben retornar error claro, nunca ignorarse silenciosamente si cambian semántica).
   - Tabla de errores (`-errno`, `NTSTATUS` o `errno` + `CF=1`).
5. **Seguridad y casos borde**:
   - Punteros nulos u opcionales, buffers de longitud 0, desbordamiento `ptr + len`, handles inválidos o pseudo-handles, alineación.
6. **Mapeo a `kernel/`**:
   - Qué primitiva neutra existente se usa o qué primitiva neutra nueva debe agregarse en `kernel/`.
7. **Plan de prueba en QEMU**:
   - Binario mínimo en `userland/tests/<os>/` y marcador exacto esperado por serial.

## Paso 3: Implementar en orden estricto
Solo después de tener la spec escrita en `docs/specs/`:
1. **Primitiva neutra en `kernel/`** (si hace falta), sin ningún tipo específico de la ABI.
2. **Tipos `#[repr(C)]` y tests de layout** (`size_of` / `offset_of!`) en `subsystems/<os>/`.
3. **Wrapper/handler en `subsystems/<os>/`** traduciendo parámetros con `copy_from_user`/`copy_to_user` y devolviendo errores propios de la personalidad.
4. **Test end-to-end en `userland/tests/<os>/`** y verificación headless en QEMU.

## Checklist de salida
- [ ] Fuente primaria consultada y citada (sin suposiciones).
- [ ] Archivo `docs/specs/<os>-<tema>.md` completo y consistente con el código.
- [ ] Casos borde (puntero inválido, handle inválido, longitud 0) contemplados en spec y código.
- [ ] Verificación de layout (`size_of`/`offset_of!`) y prueba serial en QEMU pasando.
