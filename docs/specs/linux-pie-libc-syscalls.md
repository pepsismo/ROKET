# Especificación: Linux `ET_DYN` (PIE) y syscalls de arranque `libc`

## 1. Referencias verificadas
- `../refs/linux/include/uapi/linux/elf.h`: `ET_DYN = 3` (línea 75).
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `16  64     ioctl           sys_ioctl` (línea 28)
  - `262 common newfstatat      sys_newfstatat` (línea 274)
  - `273 64     set_robust_list sys_set_robust_list` (línea 285)
  - `302 common prlimit64       sys_prlimit64` (línea 314)
  - `334 common rseq            sys_rseq` (línea 346)
- `../refs/linux/include/uapi/asm-generic/errno-base.h`: `ENOTTY = 25` (línea 29).

## 2. Semántica
- **`ET_DYN` (PIE)**: se carga en una dirección base fija en espacio de usuario (`PIE_LOAD_BASE = 0x0000_0000_4000_0000`), sumando `load_bias` a cada `PT_LOAD.p_vaddr` y a `e_entry`.
- **`sys_ioctl` (`16`)**: valida el FD y retorna `-ENOTTY` (`-25`) en consola/archivos (comportamiento estándar esperado por `isatty()`/`libc`).
- **`sys_newfstatat` (`262`, `dirfd, path, statbuf, flags`)**: si `AT_EMPTY_PATH (0x1000)` y `path == ""`, delega en `sys_fstat(dirfd, statbuf)`; de lo contrario abre la ruta solo lectura, consulta `fstat` y cierra el handle temporal.
- **`sys_set_robust_list` (`273`, `head, len`)**: valida `len == 24` (`sizeof(struct robust_list_head)`) y retorna `0`.
- **`sys_prlimit64` (`302`, `pid, resource, new_limit, old_limit`)**: si `old_limit != 0`, escribe `rlimit64 { rlim_cur = 8 MiB, rlim_max = 64 MiB }` (o límites de FD `256`) vía `copy_to_user` y retorna `0`.
- **`sys_rseq` (`334`)**: retorna `-ENOSYS` (`-38`), fallback estándar soportado por glibc/musl.
