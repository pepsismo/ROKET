# Especificación: Linux `mmap`, `munmap`, `brk`, `arch_prctl`, `read`, `close`, `getpid`/`gettid`, `auxv` (`x86_64`)

## 1. Referencias verificadas
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `0   common  read             sys_read` (línea 12)
  - `3   common  close            sys_close` (línea 15)
  - `9   common  mmap             sys_mmap` (línea 21)
  - `11  common  munmap           sys_munmap` (línea 23)
  - `12  common  brk              sys_brk` (línea 24)
  - `39  common  getpid           sys_getpid` (línea 51)
  - `158 common  arch_prctl       sys_arch_prctl` (línea 170)
  - `186 common  gettid           sys_gettid` (línea 198)
  - `218 common  set_tid_address  sys_set_tid_address` (línea 230)
- `../refs/linux/arch/x86/include/uapi/asm/prctl.h`:
  - `ARCH_SET_FS = 0x1002` (línea 6), `ARCH_GET_FS = 0x1003` (línea 7)
- `../refs/linux/include/uapi/asm-generic/mman-common.h` y `include/uapi/linux/mman.h`:
  - `PROT_READ = 0x1`, `PROT_WRITE = 0x2`, `PROT_EXEC = 0x4`
  - `MAP_PRIVATE = 0x02`, `MAP_FIXED = 0x10`, `MAP_ANONYMOUS = 0x20`
- `../refs/linux/include/uapi/linux/auxvec.h`:
  - `AT_NULL = 0`, `AT_PHDR = 3`, `AT_PHENT = 4`, `AT_PHNUM = 5`, `AT_PAGESZ = 6`, `AT_ENTRY = 9`

## 2. Firmas y convención de llamada (`x86_64` SysV)
1. **`sys_read(fd=rdi, buf=rsi, count=rdx)` (`RAX = 0`)**:
   - Lee hasta `count` bytes desde `ObjectTable::get(fd, Rights::READ)` y los escribe en `buf` mediante `copy_to_user`.
   - `count == 0` valida el handle y devuelve `0`.
2. **`sys_close(fd=rdi)` (`RAX = 3`)**:
   - Cierra el handle vía `ObjectTable::close(fd)`. Devuelve `0` o `-EBADF`.
3. **`sys_mmap(addr=rdi, length=rsi, prot=rdx, flags=r10, fd=r8, offset=r9)` (`RAX = 9`)**:
   - Fase actual soporta mapeos anónimos privados: `(flags & (MAP_PRIVATE | MAP_ANONYMOUS)) == (MAP_PRIVATE | MAP_ANONYMOUS)`.
   - Mapeos respaldados por archivo (`!MAP_ANONYMOUS`) devuelven `-ENOSYS`.
   - `length == 0` devuelve `-EINVAL`. `length` se alinea hacia arriba a 4 KiB.
   - Respeta **W^X**: `PROT_WRITE | PROT_EXEC` simultáneos devuelven `-EACCES`.
   - Devuelve dirección virtual base (`>= 0`) o `-errno`.
4. **`sys_munmap(addr=rdi, length=rsi)` (`RAX = 11`)**:
   - `addr` debe estar alineada a 4 KiB y `length > 0`; alinea `length` a 4 KiB y libera vía `AddressSpace::unmap`.
   - Devuelve `0` o `-EINVAL` / `-ENOMEM`.
5. **`sys_brk(addr=rdi)` (`RAX = 12`)**:
   - `addr == 0` devuelve el `brk` actual del proceso.
   - Si `addr > current_brk`: mapea páginas anónimas `RW+NX` en `[align_up(current_brk), align_up(addr))` y actualiza `current_brk`.
   - Si `addr < initial_brk` o falla el mapeo: devuelve el `current_brk` sin modificar (semántica Linux: `brk` retorna el break actual en error).
6. **`sys_arch_prctl(code=rdi, addr=rsi)` (`RAX = 158`)**:
   - `ARCH_SET_FS (0x1002)`: valida dirección canónica de usuario (`< USER_MAX_ADDR`), guarda `user_fs_base` y escribe `IA32_FS_BASE`. Devuelve `0` o `-EFAULT`.
   - `ARCH_GET_FS (0x1003)`: copia el `u64` actual de `FS_BASE` a `addr` vía `copy_to_user`. Devuelve `0` o `-EFAULT`.
   - Otros códigos devuelven `-EINVAL`.
7. **`sys_getpid()` (`RAX = 39`)**, **`sys_gettid()` (`RAX = 186`)**, **`sys_set_tid_address(tidptr=rdi)` (`RAX = 218`)**:
   - Devuelven el `PID`/`TID` del proceso/hilo actual (`set_tid_address` almacena el puntero `clear_child_tid` y retorna el `TID`).

## 3. Stack inicial Linux SysV AMD64 (`auxv`)
Al entrar a `_start`, `RSP` está alineado a 16 bytes y apunta a:
```text
[RSP +  0] = argc (1)
[RSP +  8] = argv[0] (puntero a "hello.elf\0" en el stack)
[RSP + 16] = NULL (fin de argv)
[RSP + 24] = NULL (fin de envp)
[RSP + 32] = AT_PAGESZ (6)
[RSP + 40] = 4096
[RSP + 48] = AT_ENTRY (9)
[RSP + 56] = e_entry
[RSP + 64] = AT_NULL (0)
[RSP + 72] = 0
```

## 4. Mapeo a primitivas neutras de `kernel/`
- `mmap`/`munmap`/`brk` -> `AddressSpace::reserve` + `commit` / `unmap` y `paging::map_page`.
- `arch_prctl` -> `context::write_fs_base` / `read_fs_base` + `uaccess::copy_to_user`.
- `read`/`close` -> `ObjectTable::get`/`close` + `uaccess::copy_to_user`.

## 5. Plan de prueba en QEMU
- Actualizar `userland/tests/linux/hello.S` para verificar:
  1. `argc == 1` y `AT_PAGESZ == 4096` en el stack inicial.
  2. `brk(0)` -> expandir +4096 bytes -> escribir/leer en el heap `brk`.
  3. `mmap(NULL, 4096, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0)` -> escribir/leer -> `munmap`.
  4. `arch_prctl(ARCH_SET_FS, tls_ptr)` -> leer un `u64` desde `fs:[0]` en Ring 3 para confirmar TLS real!
  5. `sys_write(1, "[TEST:linux-elf] PASS\n", ...)` + `sys_exit_group(0)`.
