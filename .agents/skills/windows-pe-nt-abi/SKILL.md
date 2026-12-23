---
name: windows-pe-nt-abi
description: >-
  Use when implementing or debugging the Windows personality under
  subsystems/windows/: PE32+ header parsing, base relocations, IAT resolution,
  TEB/PEB mapping via GS_BASE, Win64 vs System V calling convention boundaries
  (32-byte shadow space), NTSTATUS codes, and Wine/ReactOS open-source DLL integration.
---

# Windows ABI: PE32+, TEB/PEB y Syscalls NT (`x86_64`)

Guía para desarrollar `subsystems/windows/` sobre las primitivas neutras de `kernel/`.

## 1. Parseo seguro de `PE32+` (`x86_64`)
Validar estrictamente cada campo antes de calcular offsets (sin `.unwrap()` ni indexación directa):
1. **`IMAGE_DOS_HEADER`**: `e_magic == 0x5A4D` (`"MZ"`), `e_lfanew` dentro de los límites del archivo y alineado.
2. **`IMAGE_NT_HEADERS64`**: `Signature == 0x00004550` (`"PE\0\0"`).
3. **`IMAGE_FILE_HEADER`**: `Machine == 0x8664` (`IMAGE_FILE_MACHINE_AMD64`), `NumberOfSections` razonable.
4. **`IMAGE_OPTIONAL_HEADER64`**: `Magic == 0x020B` (`PE32+`), `SectionAlignment` potencia de 2 (`>= 0x1000`), `SizeOfImage`, `AddressOfEntryPoint`, `ImageBase`, `DataDirectory[0..16]`.
5. **Mapeo de secciones**:
   - Mapear cabeceras + cada `IMAGE_SECTION_HEADER` respetando `VirtualAddress`, `VirtualSize` (zero-fill del resto) y `RawData`.
   - Traducir `Characteristics` (`IMAGE_SCN_MEM_READ/WRITE/EXECUTE`) a permisos VMA del kernel manteniendo W^X siempre que sea posible.
6. **Relocalizaciones base** (`DataDirectory[5]`, `.reloc`):
   - Si la imagen no carga en `ImageBase`, aplicar `delta = actual_base.wrapping_sub(preferred_base)` a entradas `IMAGE_REL_BASED_DIR64` (tipo `10`); ignorar `IMAGE_REL_BASED_ABSOLUTE` (tipo `0`).
7. **IAT (Import Address Table, `DataDirectory[1]`)**:
   - Recorrer `IMAGE_IMPORT_DESCRIPTOR` hasta descriptor nulo.
   - Resolver cada DLL importada (p. ej. `ntdll.dll`, `kernel32.dll`, `kernelbase.dll`) buscando sus `IMAGE_EXPORT_DIRECTORY` por nombre u ordinal y escribiendo la dirección resuelta en `FirstThunk`.

## 2. `TEB` / `PEB` y registro `GS`
- En Windows `x86_64`, el segmento `GS` en ring 3 apunta al **`TEB`** del hilo actual (`gs:[0x30]` = puntero al propio `TEB`, `gs:[0x60]` = puntero al `PEB`).
- En `kernel/`: mantener `KERNEL_GS_BASE` (`MSR 0xC000_0102`) y `GS_BASE` (`MSR 0xC000_0101`) separados usando `swapgs` al cruzar entre CPL3 y CPL0.
- Campos mínimos críticos a verificar con `offset_of!` en `docs/specs/windows-teb-peb.md`:
  - `TEB.NtTib.StackBase` (`0x08`), `StackLimit` (`0x10`), `Self` (`0x30`), `ClientId` (`0x40`), `ProcessEnvironmentBlock` (`0x60`), `LastErrorValue` (`0x68`), `TlsSlots` (`0x1480`).
  - `PEB.ImageBaseAddress` (`0x10`), `Ldr` (`0x18`), `ProcessParameters` (`0x20`), `ProcessHeap` (`0x30`).
- **Nunca asumir offsets de memoria**: verificar contra cabeceras de Wine (`include/winternl.h`) o ReactOS (`sdk/include/ndk/pstypes.h`).

## 3. Convenciones de llamada: Win64 vs System V AMD64
Separar estrictamente ambas ABI en fronteras de código y trampolines:

| Aspecto | Microsoft x64 (`extern "win64"`) | System V AMD64 (`extern "sysv64"`) |
| :--- | :--- | :--- |
| Args enteros | `RCX, RDX, R8, R9` + stack | `RDI, RSI, RDX, RCX, R8, R9` + stack |
| Shadow space | **32 bytes obligatorios** reservados por el caller | Ninguno |
| Alineación stack | 16 bytes antes de `call` | 16 bytes antes de `call` |
| Callee-saved | `RBX, RBP, RDI, RSI, R12-R15, XMM6-XMM15` | `RBX, RBP, R12-R15` |
| Syscall `x86_64` | `RAX` = SSN, `R10` = arg1 (`RCX` movido), `RDX, R8, R9`, stack `[RSP+0x28..]` | `RAX` = num, `RDI, RSI, RDX, R10, R8, R9` |

- Todo entrypoint o callback invocado desde código Windows o DLL PE debe declararse `extern "win64"` (o tener stub ASM que reserve 32 bytes de *shadow space* y alinee `RSP`).
- En syscalls NT con >4 argumentos, leer los argumentos 5+ desde el stack de usuario mediante `copy_from_user` respetando el *shadow space* (`RSP + 0x28`, `0x30`, ...).

## 4. `NTSTATUS` y Object Manager
- Retornar siempre códigos `NTSTATUS` estándar (`u32`, `#[repr(transparent)]`):
  - `0x0000_0000` (`STATUS_SUCCESS`)
  - `0xC000_0005` (`STATUS_ACCESS_VIOLATION`)
  - `0xC000_0008` (`STATUS_INVALID_HANDLE`)
  - `0xC000_000D` (`STATUS_INVALID_PARAMETER`)
  - `0xC000_0002` (`STATUS_NOT_IMPLEMENTED`)
  - `0xC000_0017` (`STATUS_NO_MEMORY`)
- Traducir `KernelError` -> `NTSTATUS` en un único módulo de `subsystems/windows/`; jamás exponer `NTSTATUS` dentro de `kernel/`.
- Pseudo-handles reservados (`NtCurrentProcess = -1isize`, `NtCurrentThread = -2isize`) se resuelven en `subsystems/windows/` antes de consultar la tabla neutra de handles del núcleo.

## 5. Estrategia con DLLs Open Source (Wine / ReactOS)
- **Fase inicial (sin DLLs pesadas)**: cargar `.exe` PE32+ mínimo compilado con `x86_64-w64-mingw32-gcc -nostdlib` que invoque directamente `syscall` NT o un stub mínimo de `ntdll.dll`.
- **Fase intermedia**: proveer una `ntdll.dll` delgada (o compilada de ReactOS/Wine) cuyas funciones `Nt*`/`Zw*` emitan la instrucción `syscall` hacia `subsystems/windows/`, dejando que `kernelbase.dll`/`kernel32.dll` open source implementen la API Win32 en espacio de usuario.
- Compilación rápida de test PE32+ en Linux:
  ```bash
  x86_64-w64-mingw32-gcc -nostdlib -e _start -o test.exe test.c
  llvm-objdump -p test.exe | head -n 60
  ```

## Checklist de verificación PE/NT
- [ ] Especificación creada en `docs/specs/windows-*.md` con referencia a Wine/ReactOS.
- [ ] `size_of` y `offset_of!` verificados para todas las structs `PE32+`, `TEB`, `PEB` y argumentos NT.
- [ ] `shadow space` de 32 bytes y `extern "win64"` auditados en el salto a ring 3 y syscalls con >4 args.
- [ ] Binario de prueba compilado con `x86_64-w64-mingw32-gcc` ejecutado y validado por serial en QEMU.
