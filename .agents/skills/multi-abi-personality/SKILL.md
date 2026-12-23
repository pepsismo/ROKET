---
name: multi-abi-personality
description: >-
  Use when designing or extending the kernel-neutral abstraction layer
  (processes, threads, VMAs, unified handle/FD table, synchronization, IPC)
  and mapping Linux, Windows, or macOS personalities onto it without duplicating
  core logic or leaking OS-specific ABI types into kernel/.
---

# Arquitectura Multipersonalidad sin Duplicación

Patrón para mantener `kernel/` 100% neutro de ABI mientras `subsystems/{linux,windows,macos}/` traducen sus convenciones sobre las mismas primitivas.

## 1. Principio fundamental: Núcleo Neutro + Adaptadores Finos
- `kernel/` modela **capacidades**, nunca formatos ni semánticas de un solo SO.
- Cada proceso almacena un identificador/trait de personalidad (`PersonalityKind` o `Box<dyn Personality>`), resuelto al cargar el binario (`ELF` -> Linux, `PE32+` -> Windows, `Mach-O` -> macOS).
- El trap de `syscall` en `kernel/` guarda el `TrapFrame` neutro (`RAX..R15`, `RIP`, `RSP`, `RFLAGS`) y delega el despacho al manejador registrado por la personalidad del proceso actual.

## 2. Primitivas neutras de `kernel/` y su mapeo por personalidad

| Primitiva en `kernel/` | Linux (`subsystems/linux/`) | Windows (`subsystems/windows/`) | macOS (`subsystems/macos/`) |
| :--- | :--- | :--- | :--- |
| `AddressSpace` + `Vma` | `mmap` / `munmap` / `mprotect` / `brk` | `NtAllocateVirtualMemory` / `NtProtectVirtualMemory` | `mmap` / `vm_allocate` / `vm_protect` |
| `ObjectTable<KernelObject>` | `FD` (`0, 1, 2, ...`, menor libre) | `HANDLE` (múltiplos de 4, pseudo-handles `-1`, `-2`) | `FD` BSD + Mach ports mínimos |
| `Process` / `Thread` | `PID`/`TID`, `FS_BASE` (TLS), `clone`/`exit_group` | `ClientId`, `TEB`/`PEB` en `GS_BASE`, `NtTerminateProcess` | `PID`, `thread_selfid`, `exit` |
| `SyncObject` (Event/Futex) | `futex` | `NtWaitForSingleObject` / Events / Mutants | `ulock_wait` / semáforos básicos |
| `VfsNode` / `IoStream` | `openat`/`read`/`write`/`close` | `NtCreateFile`/`NtReadFile`/`NtWriteFile`/`NtClose` | `open`/`read`/`write`/`close` |
| `KernelError` | `-ENOENT`, `-EFAULT`, `-EINVAL`, ... | `STATUS_OBJECT_NAME_NOT_FOUND`, `STATUS_ACCESS_VIOLATION`, ... | `errno` BSD con `CF=1` en `RFLAGS` |

## 3. Reglas de diseño de cada primitiva

### Tabla unificada de Objetos (`ObjectTable`)
- `kernel/` gestiona `Arc<dyn KernelObject>` (o enum cerrado `KernelObject { File, Pipe, Console, Event, Section, Process, Thread }`) con permisos/derechos (`Rights`: `READ`, `WRITE`, `WAIT`, `DUP`, `CLOSE`).
- Las políticas de numeración viven en el subsistema:
  - Linux/macOS piden `alloc_lowest()` (`FD >= 0`).
  - Windows pide `alloc_aligned(4)` o traduce `handle >> 2` a índice interno, filtrando pseudo-handles antes de acceder a la tabla.

### Gestión de memoria virtual (`AddressSpace` / `Vma`)
- `Vma` almacena rango `[start, end)`, permisos neutros (`R/W/X/USER`), respaldo (`Anonymous`, `FileBacked`, `DeviceMmio`) y estado (`Reserved` vs `Committed`).
- Soportar explícitamente **Reserve + Commit** desde el diseño inicial: Linux usa commit directo o demand-paging; Windows (`MEM_RESERVE` / `MEM_COMMIT` en `NtAllocateVirtualMemory`) requiere distinguir ambos estados sin hacks posteriores.

### Contexto de hilo y registros de segmento (`FS_BASE` / `GS_BASE`)
- `ThreadArchState` en `kernel/` guarda ambos valores neutros: `user_fs_base: u64` y `user_gs_base: u64`.
- Linux configura `user_fs_base` (`arch_prctl(ARCH_SET_FS)`).
- Windows configura `user_gs_base` (puntero al `TEB`).
- macOS configura `user_gs_base` (TSD de pthread) según necesidad.
- El scheduler restaura ambos en cada cambio de contexto sin saber qué personalidad los usa.

### Errores y convenciones de retorno
- `kernel/` devuelve exclusivamente `Result<T, KernelError>`.
- Cada subsistema implementa `From<KernelError>` hacia su tipo de error (`LinuxErrno`, `NtStatus`, `BsdErrno`) y escribe el resultado en los registros del `TrapFrame`:
  - Linux: `RAX = valor` o `-errno`.
  - Windows: `RAX = NTSTATUS`.
  - macOS BSD: `RAX = valor` con `RFLAGS.CF = 0`, o `RAX = errno` positivo con `RFLAGS.CF = 1`.

## 4. Detección del formato en `exec` / cargador unificado
1. Leer primeros 64 bytes del binario de forma segura.
2. Identificar magia:
   - `\x7FELF` -> despachar a `subsystems/linux` (`ElfLoader`).
   - `MZ` + firma `PE\0\0` en `e_lfanew` -> despachar a `subsystems/windows` (`PeLoader`).
   - `0xFEEDFACF` / `0xCFFAEDFE` (`MH_MAGIC_64`) -> despachar a `subsystems/macos` (`MachOLoader`).
3. El cargador usa la API de `AddressSpace` del núcleo para mapear segmentos, crear el stack inicial con el layout de su ABI y devolver `(entry_ip, initial_sp, user_fs_base, user_gs_base)`.

## Checklist de revisión arquitectónica
- [ ] ¿Puede compilar `kernel/` sin depender de ninguno de los crates en `subsystems/`?
- [ ] ¿Se evitó duplicar lógica de VMA, scheduler o I/O entre personalidades?
- [ ] ¿Están soportados `Reserved`/`Committed` y derechos de handle de forma neutra?
- [ ] ¿Los errores y registros de retorno se traducen únicamente en la frontera de `subsystems/<os>/`?
