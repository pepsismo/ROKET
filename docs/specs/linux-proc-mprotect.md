# Especificación: Linux `mprotect`, `fork`, `execve`, `wait4` (`x86_64`)

## 1. Referencias verificadas
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `10 common mprotect sys_mprotect` (línea 22)
  - `57 common fork     sys_fork` (línea 69)
  - `59 64     execve   sys_execve` (línea 71)
  - `61 common wait4    sys_wait4` (línea 73)
- `../refs/linux/include/uapi/asm-generic/errno-base.h`:
  - `ECHILD = 10` (línea 14)

## 2. Semántica y contratos
1. **`sys_mprotect` (`10`, `rdi=addr, rsi=len, rdx=prot`)**:
   - `addr` debe estar alineada a 4 KiB; `len == 0` retorna `0`.
   - Respeta W^X (`PROT_WRITE | PROT_EXEC` simultáneos -> `-EACCES`).
   - Actualiza las PTEs activas con `invlpg` y los permisos de la VMA.
2. **`sys_fork` (`57`)**:
   - Clona el espacio de direcciones del proceso actual (`clone_user_pml4`, copia profunda de páginas de usuario `PRESENT | USER`), `ObjectTable`, `brk`, `FS_BASE`, `GS_BASE`, `FxSaveArea` y `TrapFrame`.
   - El proceso padre recibe `child_pid` (`> 0`) en `RAX`; el proceso hijo despierta en Ring 3 en la instrucción siguiente a `syscall` con `RAX = 0`.
3. **`sys_execve` (`59`, `rdi=filename, rsi=argv, rdx=envp`)**:
   - Lee `filename` con `copy_from_user` y carga el binario desde el VFS (`FAT32`).
   - Detección neutra multipersonalidad: `\x7FELF` -> personalidad Linux; `MZ`+`PE\0\0` -> personalidad Windows (con `.reloc`, IAT `ntdll.dll`, `PEB`/`TEB` en `GS_BASE`).
   - Reemplaza `pml4_phys`, `AddressSpace`, `PersonalityId` y entra en Ring 3 en el nuevo `entry_ip` (no retorna en éxito).
4. **`sys_wait4` (`61`, `rdi=pid, rsi=wstatus_ptr, rdx=options, r10=rusage`)**:
   - Espera (cediendo con `yield_now`) a que el proceso hijo `pid` termine.
   - Si `wstatus_ptr != 0`, escribe `((exit_code & 0xFF) << 8)` vía `copy_to_user` y retorna `child_pid`.

## 3. Plan de prueba en QEMU
- `c_app.elf` (Linux ELF64) prueba `mprotect` (cambia página `mmap` de `RW` a `RO`), hace `fork()`, el hijo ejecuta `execve("/boot/hello_win.exe", ...)` (cruzando de Linux a Windows PE32+!), y el padre recoge `WEXITSTATUS(status) == 0` con `wait4`!
