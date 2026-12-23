# Especificación: Ampliación macOS (`stat64`, `fstat64`, `lseek`, `fork`, `execve`, `wait4` y Mach-O multi-segmento en C)

## Referencias verificadas (`/home/pep/Projects/refs/xnu`)
- `bsd/kern/syscalls.master` (`SYSCALL_CLASS_UNIX = 0x0200_0000`):
  - `2 fork` (`0x2000002`)
  - `7 wait4` (`0x2000007`)
  - `59 execve` (`0x200003B`)
  - `199 lseek` (`0x20000C7`)
  - `338 stat64` (`0x2000152`)
  - `339 fstat64` (`0x2000153`)
- `bsd/sys/stat.h` (`struct stat64`, `144` bytes):
  - `st_dev: i32` (`0`), `st_mode: u16` (`4`), `st_nlink: u16` (`6`), `st_ino: u64` (`8`),
    `st_uid: u32` (`16`), `st_gid: u32` (`20`), `st_rdev: i32` (`24`), `_pad0: u32` (`28`),
    `times: [u8; 64]` (`32..96`), `st_size: i64` (`96`), `st_blocks: i64` (`104`),
    `st_blksize: i32` (`112`), `st_flags: u32` (`116`), `st_gen: u32` (`120`),
    `st_lspare: i32` (`124`), `st_qspare: [i64; 2]` (`128..144`).
- `bsd/kern/kern_fork.c`:
  - Convención Darwin `x86_64` para `fork()`:
    - Padre: `CF = 0`, `RAX = child_pid`, `RDX = 0`.
    - Hijo: `CF = 0`, `RAX = 0`, `RDX = 1`.
