# Especificación: Linux `fstat`, `lseek`, `dup2`, `uname`, `getcwd`, `clock_gettime`, `pipe2`, `getrandom` (`x86_64`)

## 1. Referencias verificadas
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `5   common fstat         sys_newfstat` (línea 17)
  - `8   common lseek         sys_lseek` (línea 20)
  - `33  common dup2          sys_dup2` (línea 45)
  - `63  common uname         sys_newuname` (línea 75)
  - `79  common getcwd        sys_getcwd` (línea 91)
  - `228 common clock_gettime sys_clock_gettime` (línea 240)
  - `293 common pipe2         sys_pipe2` (línea 305)
  - `318 common getrandom     sys_getrandom` (línea 330)
- `../refs/linux/arch/x86/include/uapi/asm/stat.h` (líneas 83-104): `struct stat` x86_64 (`size_of == 144`, `st_mode` @ `24`, `st_size` @ `48`).
- `../refs/linux/include/uapi/linux/utsname.h` (líneas 25-32): `struct new_utsname` (`6 * 65 = 390` bytes).

## 2. Semántica y contratos
1. **`sys_fstat` (`5`, `rdi=fd, rsi=statbuf`)**:
   - Consulta metadatos neutros del objeto (`ObjectMeta { kind, size }`) y escribe `Stat64` (`st_mode`: `S_IFREG=0o100644`, `S_IFCHR=0o020666`, `S_IFIFO=0o010666`; `st_nlink=1`, `st_blksize=4096`, `st_size`).
2. **`sys_lseek` (`8`, `rdi=fd, rsi=offset, rdx=whence`)**:
   - `SEEK_SET=0`, `SEEK_CUR=1`, `SEEK_END=2`. Delega en `KernelObject::seek`. Devuelve nuevo offset o `-ESPIPE` (`-29`) en pipes/consola, `-EINVAL` en offset negativo.
3. **`sys_dup2` (`33`, `rdi=oldfd, rsi=newfd`)**:
   - Valida `oldfd`; si `oldfd == newfd` devuelve `newfd`. Si son distintos, duplica sobre el slot `newfd` (`ObjectTable::duplicate_to`).
4. **`sys_uname` (`63`, `rdi=buf`)**:
   - Escribe `NewUtsname` (`sysname="Linux"`, `nodename="roket"`, `release="6.6.0-roket"`, `version="#1 SMP"`, `machine="x86_64"`, `domainname="(none)"`) vía `copy_to_user`.
5. **`sys_getcwd` (`79`, `rdi=buf, rsi=size`)**:
   - Escribe `"/\0"` en `buf` si `size >= 2` (sino `-ERANGE = -34`); devuelve `2` (longitud incluyendo NUL, semántica Linux `sys_getcwd`).
6. **`sys_clock_gettime` (`228`, `rdi=clk_id, rsi=tp`)**:
   - Soporta `CLOCK_REALTIME (0)` y `CLOCK_MONOTONIC (1)`; escribe `Timespec { tv_sec, tv_nsec }` derivado de `timer_ticks()` (10 ms/tick) vía `copy_to_user`.
7. **`sys_pipe2` (`293`, `rdi=pipefd_ptr, rsi=flags`)**:
   - Crea un `PipeObject` compartido con dos handles: `[read_fd (READ|DUP|CLOSE), write_fd (WRITE|DUP|CLOSE)]` y escribe `[i32; 2]` en `pipefd_ptr` vía `copy_to_user`.
8. **`sys_getrandom` (`318`, `rdi=buf, rsi=buflen, rdx=flags`)**:
   - Genera bytes pseudoaleatorios en bloques acotados (semilla `rdtsc` + xorshift64*) y los copia al usuario con `copy_to_user`; retorna cantidad escrita.

## 3. Plan de prueba en QEMU
- Extender `userland/tests/linux/c_app.c` para ejercitar `uname`, `getcwd`, `fstat`, `lseek`, `pipe2` + `dup2` (escribir en write-end duplicado y leer en read-end), `clock_gettime` y `getrandom`.
