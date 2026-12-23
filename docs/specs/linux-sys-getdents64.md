# Especificación: Linux `sys_getdents64` (`x86_64`)

## 1. Referencias verificadas
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`: `217 common getdents64 sys_getdents64` (línea 229).
- `../refs/linux/include/linux/dirent.h`: `struct linux_dirent64` (líneas 5-11):
  - `d_ino: u64` (`0`), `d_off: i64` (`8`), `d_reclen: u16` (`16`), `d_type: u8` (`18`, `DT_DIR=4`, `DT_REG=8`), `d_name[]` (`19`, NUL-terminado).
  - `d_reclen` alineado a 8 bytes: `(19 + name.len() + 1 + 7) & !7`.

## 2. Semántica
- `RAX = 217`, `RDI = fd`, `RSI = dirp`, `RDX = count`.
- Lee entradas sucesivas del directorio abierto (`DirObject`) y las serializa en `dirp` vía `copy_to_user`.
- Retorna el total de bytes escritos (`0` al llegar al final del directorio) o `-EBADF`/`-EINVAL`/`-EFAULT`.
