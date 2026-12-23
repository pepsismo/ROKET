# Especificación: Windows NT Syscalls (`NtWriteFile`, `NtClose`, `NtAllocateVirtualMemory`, `NtTerminateProcess`)

## 1. Referencias verificadas
- `../refs/wine/include/ntstatus.h`:
  - `STATUS_SUCCESS = 0x00000000` (línea 91)
  - `STATUS_NOT_IMPLEMENTED = 0xC0000002` (línea 280)
  - `STATUS_ACCESS_VIOLATION = 0xC0000005` (línea 283)
  - `STATUS_INVALID_HANDLE = 0xC0000008` (línea 286)
  - `STATUS_INVALID_PARAMETER = 0xC000000D` (línea 291)
  - `STATUS_NO_MEMORY = 0xC0000017` (línea 301)
- `../refs/wine/include/winternl.h`:
  - `NtAllocateVirtualMemory` (línea 4791)
  - `NtClose` (línea 4813)
  - `NtTerminateProcess` (línea 5052)
  - `NtWriteFile` (línea 5072)

## 2. Convención de llamada NT `x86_64`
- Instrucción: `syscall` (Ring 3 -> Ring 0).
- `RAX` = SSN (Service System Number, numeración estándar Windows 10/11 x64):
  - `NtWriteFile = 0x0008`
  - `NtClose = 0x000F`
  - `NtAllocateVirtualMemory = 0x0018`
  - `NtTerminateProcess = 0x002C`
- Argumentos: `arg1 = R10` (`RCX` movido por el stub de usuario antes de `syscall`), `arg2 = RDX`, `arg3 = R8`, `arg4 = R9`, `arg5+ = [user_rsp + 0x28]`, `[user_rsp + 0x30]`, `[user_rsp + 0x38]`, ... (leídos con `copy_from_user`).
- Retorno: `RAX = NTSTATUS` (`u32` extendido a `u64`).

## 3. Semántica y casos borde
1. **`NtWriteFile` (`0x0008`)**:
   - `FileHandle (R10)`, `IoStatusBlock ([RSP+0x28])`, `Buffer ([RSP+0x30])`, `Length ([RSP+0x38])`.
   - Traduce `HANDLE` (múltiplo de 4: `handle >> 2`) a `HandleId` neutro del núcleo (`0x4` -> `HandleId(1)` stdout).
   - Copia en bloques de 256 bytes vía `copy_from_user`, escribe en el objeto neutro y escribe `IO_STATUS_BLOCK { Status = STATUS_SUCCESS, Information = written }` en usuario vía `copy_to_user` (si `IoStatusBlock != 0`).
2. **`NtClose` (`0x000F`)**:
   - Valida handle (rechaza pseudo-handles `-1`/`-2` con `STATUS_INVALID_HANDLE`) y delega en `ObjectTable::close`.
3. **`NtAllocateVirtualMemory` (`0x0018`)**:
   - `ProcessHandle (R10)` debe ser `NtCurrentProcess` (`-1isize`).
   - Lee `*BaseAddress (RDX)` y `*RegionSize (R9)` vía `copy_from_user`; lee `AllocationType ([RSP+0x28])` (`MEM_COMMIT=0x1000`, `MEM_RESERVE=0x2000`) y `Protect ([RSP+0x30])` (`PAGE_READWRITE=0x04`, `PAGE_READONLY=0x02`).
   - Delega en `AddressSpace::reserve` + `commit` y escribe la dirección y tamaño alineado resultantes vía `copy_to_user`.
4. **`NtTerminateProcess` (`0x002C`)**:
   - `ProcessHandle (R10)` = `0` o `NtCurrentProcess` (`-1isize`), `ExitStatus (RDX)`.
   - Termina el proceso y vuelve al scheduler del núcleo.

## 4. Traducción de errores (`HostError -> NTSTATUS`)
- `BadHandle` -> `STATUS_INVALID_HANDLE` (`0xC0000008`)
- `BadAddress` -> `STATUS_ACCESS_VIOLATION` (`0xC0000005`)
- `InvalidArgument` -> `STATUS_INVALID_PARAMETER` (`0xC000000D`)
- `OutOfMemory` -> `STATUS_NO_MEMORY` (`0xC0000017`)
- `PermissionDenied` -> `STATUS_ACCESS_VIOLATION` (`0xC0000005`)
- `NotSupported` -> `STATUS_NOT_IMPLEMENTED` (`0xC0000002`)
