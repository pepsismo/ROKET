# Especificación: Syscalls Linux GUI/IPC (`timerfd_*`, `inotify_*`, `futex` completo)

Estado: Verificado contra headers x86_64 de Linux (`sys/timerfd.h`, `sys/inotify.h`, `linux/futex.h`).

## Principio de arquitectura
El núcleo (`kernel/`) expone únicamente objetos y primitivas neutras (`TimerObject`, `FsWatchObject`, `sync::wait` con bitset y requeue). La codificación de constantes, flags y structs Linux vive exclusivamente en `subsystems/linux/`.

## 1. `timerfd_*`
- `SYS_timerfd_create = 283` (`clockid`, `flags`)
- `SYS_timerfd_settime = 286` (`fd`, `flags`, `new_value`, `old_value`)
- `SYS_timerfd_gettime = 287` (`fd`, `curr_value`)
- Flags: `TFD_CLOEXEC = 0x80000`, `TFD_NONBLOCK = 0x800`, `TFD_TIMER_ABSTIME = 0x1`
- `struct itimerspec` (32 bytes, `#[repr(C)]`):
  - `it_interval: Timespec64` (offset `0`, 16 bytes)
  - `it_value: Timespec64` (offset `16`, 16 bytes)
- `read(fd, buf, 8)` devuelve un `u64` little-endian con el contador de expiraciones (o `-EAGAIN` si `TFD_NONBLOCK` y no venció). Compatible con `poll`/`epoll`/`select`.

## 2. `inotify_*`
- `SYS_inotify_init = 253`
- `SYS_inotify_init1 = 294` (`flags`)
- `SYS_inotify_add_watch = 254` (`fd`, `pathname`, `mask`)
- `SYS_inotify_rm_watch = 255` (`fd`, `wd`)
- Flags: `IN_CLOEXEC = 0x80000`, `IN_NONBLOCK = 0x800`
- Eventos: `IN_MODIFY = 0x2`, `IN_MOVED_TO = 0x80`, `IN_CREATE = 0x100`, `IN_DELETE = 0x200`
- `struct inotify_event` (16 bytes de cabecera + nombre alineado a 4 bytes con `\0`):
  - `wd: i32` (offset `0`)
  - `mask: u32` (offset `4`)
  - `cookie: u32` (offset `8`)
  - `len: u32` (offset `12`)
  - `name[]` (offset `16`, múltiplo de 4 bytes)
- Compatible con `poll`/`epoll`/`select`.

## 3. `futex` completo (`SYS_futex = 202`)
- `FUTEX_WAIT = 0`
- `FUTEX_WAKE = 1`
- `FUTEX_REQUEUE = 3` (`uaddr`, `op`, `val=max_wake`, `val2=max_requeue`, `uaddr2`)
- `FUTEX_CMP_REQUEUE = 4` (`uaddr`, `op`, `val=max_wake`, `val2=max_requeue`, `uaddr2`, `val3=expected`)
- `FUTEX_WAIT_BITSET = 9` (`uaddr`, `op`, `val=expected`, `timeout`, `_`, `val3=bitset`)
- `FUTEX_WAKE_BITSET = 10` (`uaddr`, `op`, `val=max_wake`, `_`, `_`, `val3=bitset`)
- `FUTEX_BITSET_MATCH_ANY = 0xffffffff`
- En `FUTEX_WAIT_BITSET` / `FUTEX_WAKE_BITSET`, `bitset == 0` retorna `-EINVAL`.
- En `FUTEX_CMP_REQUEUE`, si `*uaddr != val3`, retorna `-EAGAIN`.
