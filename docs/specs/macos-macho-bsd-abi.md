# Especificación: Personalidad macOS (`Mach-O 64-bit` + Syscalls BSD `x86_64`)

## Referencias verificadas
- `/home/pep/Projects/refs/xnu/EXTERNAL_HEADERS/mach-o/loader.h`
- `/home/pep/Projects/refs/xnu/osfmk/mach/machine.h`
- `/home/pep/Projects/refs/xnu/osfmk/mach/i386/syscall_sw.h`
- `/home/pep/Projects/refs/xnu/osfmk/mach/i386/thread_status.h`
- `/home/pep/Projects/refs/xnu/bsd/kern/syscalls.master`
- `/home/pep/Projects/refs/xnu/bsd/sys/mman.h`, `/home/pep/Projects/refs/xnu/bsd/sys/fcntl.h`

## 1. Formato binario `Mach-O 64-bit` (`x86_64`)
- **`mach_header_64`** (32 bytes):
  - `magic = 0xFEEDFACF` (`MH_MAGIC_64`)
  - `cputype = 0x01000007` (`CPU_TYPE_X86_64 = CPU_TYPE_X86 (7) | CPU_ARCH_ABI64 (0x01000000)`)
  - `filetype = 2` (`MH_EXECUTE`)
  - `ncmds`, `sizeofcmds`, `flags`, `reserved`
- **Load commands soportados**:
  - `LC_SEGMENT_64 (0x19)` (72 bytes de cabecera `segment_command_64`):
    - Se ignoran segmentos `__PAGEZERO` (`initprot == 0` y `filesize == 0`).
    - Se valida W^X (`(initprot & (VM_PROT_WRITE | VM_PROT_EXECUTE)) != (VM_PROT_WRITE | VM_PROT_EXECUTE)`).
    - `VM_PROT_READ = 1`, `VM_PROT_WRITE = 2`, `VM_PROT_EXECUTE = 4`.
  - `LC_UNIXTHREAD (0x05)`:
    - Cabecera de 8 bytes (`cmd`, `cmdsize`) + `flavor (u32) = 4 (x86_THREAD_STATE64)` + `count (u32) >= 42` + `x86_thread_state64_t` (donde `rip` está en el índice 16 de `u64`, offset 128 bytes desde el inicio del estado).
  - `LC_MAIN (0x80000028)`:
    - `entry_point_command` (24 bytes): `entryoff` relativo a la dirección base del segmento `__TEXT`.

## 2. Convención de Syscalls Darwin `x86_64`
- Instrucción `syscall`:
  - `RAX = (class << 24) | number`:
    - `SYSCALL_CLASS_MACH = 1` (`0x0100_0000`)
    - `SYSCALL_CLASS_UNIX = 2` (`0x0200_0000`)
  - Argumentos: `RDI, RSI, RDX, R10, R8, R9`
  - Retorno:
    - Éxito: `RFLAGS.CF = 0`, valor en `RAX`.
    - Error: `RFLAGS.CF = 1`, `errno` positivo en `RAX`.

## 3. Tabla inicial de syscalls BSD (`SYSCALL_CLASS_UNIX = 0x0200_0000`)
| Número | Nombre | Notas ABI |
|---:|---|---|
| `1` (`0x2000001`) | `exit(rval)` | Termina el proceso con `(rval & 0xFF)` |
| `3` (`0x2000003`) | `read(fd, buf, nbyte)` | Lee desde handle unificado |
| `4` (`0x2000004`) | `write(fd, buf, nbyte)` | Escribe hacia handle unificado |
| `5` (`0x2000005`) | `open(path, flags, mode)` | `O_RDONLY=0`, `O_WRONLY=1`, `O_RDWR=2`, `O_CREAT=0x200`, `O_TRUNC=0x400` |
| `6` (`0x2000006`) | `close(fd)` | Cierra handle |
| `20` (`0x2000014`) | `getpid()` | Devuelve PID neutro |
| `73` (`0x2000049`) | `munmap(addr, len)` | Desmapea región VMA |
| `74` (`0x200004A`) | `mprotect(addr, len, prot)` | Cambia permisos W^X |
| `197` (`0x20000C5`) | `mmap(addr, len, prot, flags, fd, pos)` | `MAP_ANON=0x1000`, `MAP_PRIVATE=0x2`, `MAP_FIXED=0x10` |
