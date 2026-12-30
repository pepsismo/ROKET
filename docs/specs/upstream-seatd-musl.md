# Especificación: Sysroot `musl` y compilación de `seatd` 0.9.3 / `libseat.so.1` desde `../refs/seatd`

Estado: Verificado contra headers x86_64 de Linux y `../refs/seatd/meson.build`.

## 1. Syscalls Linux añadidas (`subsystems/linux/src/syscall.rs`)
- `SYS_SETSOCKOPT = 54`: acepta opciones estándar de socket y retorna `0`.
- `SYS_GETSOCKOPT = 55`:
  - `SOL_SOCKET (1)` + `SO_TYPE (3)` → `SOCK_STREAM (1u32)`
  - `SOL_SOCKET (1)` + `SO_ERROR (4)` → `0u32`
  - `SOL_SOCKET (1)` + `SO_PEERCRED (17)` → `struct ucred { pid: i32, uid: u32, gid: u32 }` (12 bytes: `current_pid, 0, 0`).
- `SYS_CHMOD = 90`, `SYS_FCHMOD = 91`, `SYS_CHOWN = 92`, `SYS_FCHOWN = 93` → `0`.
- `SYS_UMASK = 95` → `0o022`.
- `SYS_GETPPID = 110` → `1`.
- `SYS_GETPGRP = 111` → `current_pid`.
- `SYS_SETSID = 112` → `current_pid`.
- `AF_UNIX` en `sys_socket`: aplica `SOCK_CLOEXEC (0x80000)` y `SOCK_NONBLOCK (0x800)`.

## 2. Sysroot `musl` (`build/sysroot-musl/`)
Construido por `scripts/build-musl-sysroot.sh` sin requerir `meson`:
- `/lib/ld-musl-x86_64.so.1` y `/lib/libc.musl-x86_64.so.1` (`musl` real desde `/home/pep/Projects/refs/musl`).
- `/usr/lib/libseat.so.1` y `/usr/include/libseat.h` (`seatd` 0.9.3 upstream desde `/home/pep/Projects/refs/seatd`).
- `/bin/seatd-upstream.elf` (`seatd` 0.9.3 upstream compilado dinámicamente contra `musl`).
- `/bin/libseat_test.elf`: prueba `libseat_open_seat` (`LIBSEAT_BACKEND=noop`), `libseat_dispatch`, `libseat_seat_name`, `libseat_close_seat` y `getsockopt(SO_PEERCRED)`.
