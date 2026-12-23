# Especificación: Ampliación POSIX Linux (`stat`/`lstat`, `access`/`faccessat`, `poll`/`ppoll`, `nanosleep`/`clock_nanosleep`, señales básicas)

## Referencias verificadas (`/home/pep/Projects/refs/linux`)
- `arch/x86/entry/syscalls/syscall_64.tbl`:
  - `4 stat`, `6 lstat`, `7 poll`, `13 rt_sigaction`, `14 rt_sigprocmask`, `21 access`, `35 nanosleep`, `62 kill`, `230 clock_nanosleep`, `234 tgkill`, `269 faccessat`, `271 ppoll`
- `include/uapi/asm-generic/poll.h`:
  - `struct pollfd` (`8` bytes): `fd: i32`, `events: i16`, `revents: i16`
  - `POLLIN = 0x0001`, `POLLOUT = 0x0004`, `POLLERR = 0x0008`, `POLLNVAL = 0x0020`
- `include/uapi/linux/stat.h`:
  - `S_IFDIR = 0o040000` (modo directorio `0o040755`), `S_IFSOCK = 0o140000` (`0o140666`)

## Semántica y mapeo neutro
- `stat(path, statbuf)` / `lstat(path, statbuf)`: delegan a la ruta de `newfstatat(AT_FDCWD, path, statbuf, 0)`. `HandleKind::Directory` reporta `0o040755`.
- `access(path, mode)` / `faccessat(dfd, path, mode)`: verifican existencia y apertura de `path` en VFS (`0` éxito, `-ENOENT`/`-EACCES` error).
- `nanosleep(req, rem)` / `clock_nanosleep(clk_id, flags, req, rem)`: validan `Timespec64` y duermen mediante `task::sleep_ns` sobre ticks calibrados del LAPIC (`10 ms/tick`).
- `poll(ufds, nfds, timeout_ms)` / `ppoll(ufds, nfds, tmo_p, sigmask)`: consultan `KernelObject::poll_status() -> (readable, writable)` (máx. 64 FDs), bloqueando hasta `timeout_ms` si ningún FD está listo.
- `rt_sigaction(sig, act, oact, sigsetsize=8)`: valida `1 <= sig <= 64`, rechaza modificar `SIGKILL(9)` / `SIGSTOP(19)` con `-EINVAL`, devuelve stub limpio `0`.
- `rt_sigprocmask(how, set, oldset, sigsetsize=8)`: lee/modifica `Process::sig_mask` (`SIG_BLOCK=0`, `SIG_UNBLOCK=1`, `SIG_SETMASK=2`).
- `kill(pid, sig)` / `tgkill(tgid, tid, sig)`: `sig == 0` valida existencia del PID; `SIGKILL(9)` / `SIGTERM(15)` terminan el proceso destino.
