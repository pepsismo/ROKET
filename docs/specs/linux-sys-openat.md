# Especificación: Linux `sys_openat` (`x86_64`)

## 1. Referencias verificadas
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `257 common openat sys_openat` (línea 269)
- `../refs/linux/include/uapi/linux/fcntl.h`:
  - `AT_FDCWD = -100` (línea 106)
- `../refs/linux/include/uapi/asm-generic/fcntl.h`:
  - `O_RDONLY = 0` (línea 19)
- `../refs/linux/include/uapi/asm-generic/errno-base.h`:
  - `ENOENT = 2` (línea 6), `EISDIR = 21` (línea 25)

## 2. Firma y convención de llamada
- `RAX = 257`, `RDI = dirfd (i32)`, `RSI = pathname (*const u8)`, `RDX = flags (u32)`, `R10 = mode (u32)`.
- Retorno: nuevo `FD` no negativo (`>= 0`) en `RAX`, o `-errno`.

## 3. Semántica y casos borde
- Copia la ruta NUL-terminada desde `pathname` mediante `copy_from_user` hasta un máximo de `256` bytes; si no hay terminador NUL o el puntero es inválido -> `-EFAULT` / `-EINVAL`.
- Solo se soporta apertura de lectura (`(flags & 0x3) == O_RDONLY`) en esta fase; otros modos devuelven `-EACCES`.
- Rutas absolutas (`/...`) o `dirfd == AT_FDCWD` se resuelven contra el VFS raíz (`FAT32`).
- Si el archivo no existe -> `-ENOENT` (`-2`). Si existe, inserta un `FileObject` con `Rights::READ | Rights::DUP | Rights::CLOSE` en el menor slot libre (`ObjectTable::insert_lowest`) y devuelve el `FD`.

## 4. Plan de prueba en QEMU
- `userland/tests/linux/c_app.c` abre `/boot/limine/limine.conf` con `openat(AT_FDCWD, ..., O_RDONLY, 0)`, lee su contenido con `read`, verifica que contiene `"roket"` y cierra el descriptor con `close`.
