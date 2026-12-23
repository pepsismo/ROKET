# Especificación: Syscalls de creación/borrado en VFS Linux (`mkdirat`, `unlinkat`)

## Referencias verificadas
- `/home/pep/Projects/refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `80 common chdir sys_chdir`
  - `258 common mkdirat sys_mkdirat`
  - `263 common unlinkat sys_unlinkat`
- `/home/pep/Projects/refs/linux/include/uapi/linux/fcntl.h`:
  - `AT_FDCWD = -100`
  - `AT_REMOVEDIR = 0x200`

## Firmas ABI (`x86_64` SysV)

### `mkdirat(int dfd, const char *pathname, umode_t mode) -> long`
- `nr = 258`
- `rdi = dfd` (se soporta `AT_FDCWD = -100` o rutas absolutas que empiecen con `/`)
- `rsi = pathname` (cadena NUL-terminated en espacio de usuario, máx 256 bytes)
- `rdx = mode` (ignorado en FAT32)
- Retorno: `0` en éxito, `-errno` en error (`-EEXIST`, `-ENOENT`, `-EINVAL`, `-EFAULT`).

### `unlinkat(int dfd, const char *pathname, int flag) -> long`
- `nr = 263`
- `rdi = dfd` (`AT_FDCWD = -100` o ruta absoluta)
- `rsi = pathname` (cadena NUL-terminated en espacio de usuario, máx 256 bytes)
- `rdx = flag` (`0` para archivos, `AT_REMOVEDIR = 0x200` para directorios vacíos; otros bits -> `-EINVAL`)
- Retorno: `0` en éxito, `-errno` en error (`-ENOENT`, `-EBUSY`, `-EINVAL`, `-EFAULT`).

## Mapeo a primitivas neutras del núcleo (`SyscallHost`)
- `SyscallHost::create_dir(&self, path: &str) -> Result<(), HostError>` -> `kernel::fs::create_dir(path)`
- `SyscallHost::remove_path(&self, path: &str) -> Result<(), HostError>` -> `kernel::fs::remove(path)`
