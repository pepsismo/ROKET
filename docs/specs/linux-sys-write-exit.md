# Especificación: Linux `sys_write`, `sys_exit`, `sys_exit_group` (`x86_64`)

## 1. Referencias verificadas
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `1   common  write       sys_write` (línea 13)
  - `20  64      writev      sys_writev` (línea 32)
  - `60  common  exit        sys_exit` (línea 72)
  - `231 common  exit_group  sys_exit_group` (línea 243)
- `../refs/linux/include/uapi/linux/uio.h`:
  - `struct iovec { void *iov_base; size_t iov_len; }` (`size_of == 16`, líneas 17-21)
- `../refs/linux/include/uapi/asm-generic/errno-base.h`:
  - `EBADF = 9` (línea 13), `EAGAIN = 11` (línea 15), `ENOMEM = 12` (línea 16), `EACCES = 13` (línea 17), `EFAULT = 14` (línea 18), `EINVAL = 22` (línea 26), `EPIPE = 32` (línea 36)
- `../refs/linux/include/uapi/asm-generic/errno.h`:
  - `ENOSYS = 38` (línea 18)

## 2. Números de syscall y convención de llamada (`x86_64` SysV)
- Instrucción: `syscall` (Ring 3 -> Ring 0).
- Número de syscall: `RAX`.
- Parámetros: `RDI` (arg0), `RSI` (arg1), `RDX` (arg2), `R10` (arg3), `R8` (arg4), `R9` (arg5).
- Retorno: `RAX` (`>= 0` en éxito, `-errno` negativo en error).

### Syscalls cubiertas
1. **`sys_write` (`RAX = 1`)**:
   - `RDI = fd: u64` (casteado a `i32` / `u32` no negativo)
   - `RSI = buf: u64` (puntero de espacio de usuario)
   - `RDX = count: usize` (cantidad de bytes)
   - Retorno: número de bytes escritos (`>= 0`) o `-errno`.
2. **`sys_exit` (`RAX = 60`)** y **`sys_exit_group` (`RAX = 231`)**:
   - `RDI = status: i32` (se usa `status & 0xFF` como código de salida).
   - No retorna al espacio de usuario (`noreturn`).

## 3. Semántica y tabla de errores (`-errno`)
| `KernelError` | Linux `-errno` | Valor |
| :--- | :--- | :--- |
| `BadHandle` | `-EBADF` | `-9` |
| `WouldBlock` | `-EAGAIN` | `-11` |
| `OutOfMemory` | `-ENOMEM` | `-12` |
| `PermissionDenied` | `-EACCES` | `-13` |
| `BadAddress` | `-EFAULT` | `-14` |
| `InvalidArgument` | `-EINVAL` | `-22` |
| `NotSupported` | `-ENOSYS` | `-38` |

- `sys_write(fd, buf, 0)`: valida que `fd` exista y tenga derecho `WRITE`; retorna `0` sin copiar memoria.
- `sys_write` con `count > 4096`: procesa en bloques acotados (ej. buffer de 256/512 bytes en stack) para no asignar heap desmedido en la ruta de syscall.
- Syscall no implementada: devuelve `-ENOSYS` (`-38`).

## 4. Seguridad y casos borde
- `fd` fuera de rango o sin permiso `Rights::WRITE` -> `-EBADF`.
- `buf == 0` con `count > 0`, overflow `buf + count`, dirección `>= USER_MAX_ADDR` o página no mapeada -> `-EFAULT` (vía `copy_from_user`).
- Cero `.unwrap()` / `.expect()` / `panic!()` en la ruta de syscall.

## 5. Mapeo a `kernel/`
- `sys_write` -> `copy_from_user` + `ObjectTable::get(HandleId(fd), Rights::WRITE)` + `KernelObject::write(...)` (FD `1` y `2` enlazados a `ConsoleObject`).
- `sys_exit` / `sys_exit_group` -> registra código de salida del proceso y llama a `task::exit_current_thread()`.

## 6. Plan de prueba en QEMU
- Binario `userland/tests/linux/hello.elf` invoca `sys_write(1, "[TEST:linux-elf] PASS\n", 22)` y `sys_exit_group(0)`.
- Verificación headless en QEMU comprobando `[TEST:linux-elf] PASS`, `[TEST:linux-exec] PASS (exit=0)` y `[BOOT] OK`.
