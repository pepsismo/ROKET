# Especificación: TTY raw + terminal VT + syscalls para correr Microsoft Edit 2.0 (Linux ELF `static-pie` musl)

Estado: **IMPLEMENTADA (Fase 6)** — TTY raw/cooked neutro en `kernel/` (`ConsoleObject` + `drivers::keyboard::console_get/set_mode`, `console_size`), traducción termios/winsize `#[repr(C)]` en `subsystems/linux` (`TCGETS/TCSETS/TCSETSW/TCSETSF/TIOCGWINSZ/TIOCSWINSZ` sobre termios kernel de 36 bytes, `VMIN` en `c_cc`), teclado xterm en raw (flechas/Home/End/Del/PgUp/PgDn/F1–F10/Esc/Ctrl+letra/Alt+tecla con drenaje completo de secuencia multi-byte), `poll` sobre stdin real con `O_NONBLOCK`→`EAGAIN`, y emulador VT en `fb_console` (CSI cursor/SGR 16/256/truecolor + BCE, erase J/K, save/restore, `?25h/l`, alt-screen `?1049h/l`, respuestas `CSI 6n` y DA `CSI ?62;4;6;22c` a la cola de entrada). Instalado en `/bin/edit.elf` (manteniendo `/boot` limpio). Verificado en QEMU: Edit abre el archivo, dibuja la UI completa y sale con `exit=0` tras Ctrl+Q → «Discard» (`[TEST:linux-edit] PASS`), y `roket-sh` restaura modo bloqueante + `termios` cooked tras `wait4`. Dos habilitadores clave: (a) reserva/commit perezoso con *splitting* real de VMAs — `mmap(PROT_NONE)` reserva la VMA (`VmaState::Reserved`) y `AddressSpace::protect` divide y commitea físicamente cada subrango tocado permitiendo crecimiento incremental de las arenas de 512 MiB de Edit; (b) el parser VT corre siempre, aunque el framebuffer no esté inicializado (`enabled` solo gatea el dibujo), así CPR/DA se responden en boot headless.

## 1. Binario objetivo (verificado)
- Fuente: `/home/pep/Projects/refs/edit` (microsoft/edit, commit `51a9090`, `edit` v2.0.0).
- Build: `cargo +nightly build --release --target x86_64-unknown-linux-musl` → 746 736 bytes.
- `readelf`: ELF64 `static-pie`, **sin `PT_INTERP`**, 4 `PT_LOAD` (R / RX / R / RW), `PT_TLS` (0x68 filesz / 0x88 memsz), 2242 relocs `R_X86_64_RELATIVE` y ninguna otra. El loader actual (`parse_elf64` + `apply_pie_relocations`) ya lo cubre. El primer `PT_LOAD` está en vaddr 0 y se desplaza con el bias `0x4000_0000`.
- Código fuente de plataforma: `crates/edit/src/sys/unix.rs` (usa `libc::termios`, `poll`/`ppoll`, `ioctl(TIOCGWINSZ)`, `sigaction(SIGWINCH)`, `fcntl(O_NONBLOCK)`, `mmap`/`mprotect`/`munmap`, `open`, `pipe`, `memfd_create`, `dlopen` opcional para ICU).
- Terminal: Edit emite y espera **secuencias VT** (CSI), no usa curses.

## 2. Syscalls usadas (extraídas con `objdump` del binario real)
Números hex de `mov $N,%eax; syscall` más 30 sitios dinámicos (`syscall()` genérico de musl: read, write, open/openat, ppoll, futex, getrandom, etc.).

| Nº | Nombre | Estado en `roket` |
| :-- | :-- | :-- |
| 0 / 1 / 3 | read / write / close | ✅ |
| 4 / 5 / 6 / 262 | stat / fstat / lstat / newfstatat | ✅ |
| 7 / 271 | poll / ppoll | ✅ (falta que `poll` sobre stdin consulte el teclado) |
| 8 | lseek | ✅ |
| 9 / 10 / 11 / 12 | mmap / mprotect / munmap / brk | ✅ |
| 13 / 14 | rt_sigaction / rt_sigprocmask | ✅ (solo guarda máscara; falta entregar `SIGWINCH`, no crítico) |
| 16 | ioctl | ⚠️ solo `FBIOGET_VSCREENINFO`; **faltan `TCGETS` 0x5401, `TCSETS` 0x5402, `TCSETSW` 0x5403, `TCSETSF` 0x5404, `TIOCGWINSZ` 0x5413** |
| 22 / 293 | pipe / pipe2 | ⚠️ solo pipe2 |
| 25 | mremap | ❌ |
| 32 | dup | ❌ (hay dup2) |
| 72 | fcntl (`F_GETFL`, `F_SETFL`, `F_SETFD`, `F_DUPFD_CLOEXEC`) | ❌ |
| 79 / 83 / 89 | getcwd / mkdir / readlink | ✅ / ❌ (solo mkdirat) / ❌ |
| 96 / 97 / 99 | gettimeofday / getrlimit / sysinfo | ❌ |
| 131 | sigaltstack | ❌ |
| 158 | arch_prctl | ✅ |
| 200 | tkill | ❌ |
| 202 | futex | ❌ (a confirmar si se usa en el camino de un solo hilo) |
| 217 / 218 / 228 / 231 | getdents64 / set_tid_address / clock_gettime / exit_group | ✅ |
| 257 / 318 | openat / getrandom | ✅ |
| 319 | memfd_create | ❌ (solo portapapeles; puede devolver `ENOSYS`) |
| rename / ftruncate / fsync | guardado de archivos | ❌ a verificar con prueba |

Punto abierto: las 30 llamadas "dinámicas" no se pudieron nombrar sin `strace`. Se verificarán ejecutando el binario en `roket` con trazado de syscalls no implementadas por serial (`[SYSCALL-ENOSYS] nr=...`).

## 3. TTY (consola neutra, `kernel/`)
Primitiva neutra nueva en `kernel/`: `ConsoleObject` con **modo de línea** (`cooked`, actual) y **modo raw**, y un `winsize` (filas, columnas). `kernel/` no conoce `termios`: expone `console_get_mode()/console_set_mode(raw, echo)` y `console_size()`. `subsystems/linux/` traduce `TCGETS/TCSETS*` (`struct termios` de 36 bytes del kernel: `c_iflag, c_oflag, c_cflag, c_lflag: u32`, `c_line: u8`, `c_cc[19]`) y `TIOCGWINSZ` (`struct winsize`: 4 × `u16`) a esa primitiva.
- Raw = sin eco, sin buffering por línea, `VMIN=0/VTIME=0` o `O_NONBLOCK`: `read` devuelve los bytes disponibles o `EAGAIN`.
- Referencias a verificar contra `../refs/linux`: `include/uapi/asm-generic/termbits.h`, `ioctls.h`, `termios.h`.

## 4. Teclado → secuencias de escape
`keyboard.rs` hoy traduce solo ASCII. Debe emitir (modo raw) secuencias xterm: flechas `ESC [ A/B/C/D`, Home/End `ESC [ H/F`, Del `ESC [ 3 ~`, PgUp/PgDn `ESC [ 5~ / 6~`, F-keys, Ctrl+letra como `0x01..0x1A`, Alt como prefijo `ESC`. Scancodes extendidos (`0xE0`) hoy se ignoran.

## 5. Emulador VT en `fb_console.rs`
Subconjunto que usa Edit (a confirmar leyendo `crates/edit/src/vt.rs` y `framebuffer.rs`): CSI `H`/`f` (posición), `A/B/C/D`, `J`, `K`, `m` (SGR: 16 colores, 256 y truecolor `38;2;r;g;b`/`48;2`), `?1049h/l` (pantalla alternativa), `?25h/l` (cursor), `?2004h/l` (bracketed paste, se ignora), `?1000`/`?1006` (mouse, se ignora), `6n` (reporte de posición del cursor, **requiere respuesta por stdin**). Debe soportar atributos por celda (fg/bg) y buffer de celdas para pantalla alternativa. Es la pieza más grande.

## 6. Plan de prueba en QEMU headless
1. `edit.elf` compilado se copia a `/boot/edit.elf`.
2. Test automatizado `[TEST:linux-edit]`: lanzar con un archivo, inyectar teclas por stdin sintético (`Ctrl+Q` para salir) y verificar salida de secuencias VT en serial (`alt screen` + `CSI ... H`) y `exit=0`.
3. Verificación manual en `--gui`: abrir, escribir, guardar (`Ctrl+S`) y comprobar con `mtype` en el host.

## 7. Orden de implementación propuesto
1. `ioctl` TTY + `winsize` + modo raw en `ConsoleObject` (neutral).
2. `fcntl`, `dup`, `pipe`, `getrlimit`, `gettimeofday`, `sysinfo`, `sigaltstack`, `tkill`, `readlink`, `mkdir`, `mremap`, `futex` mínimo.
3. Traza de syscalls no implementadas (`ENOSYS`) para cazar las dinámicas.
4. Teclado con secuencias de escape.
5. Emulador VT.
6. Integración, guardado y `[TEST:linux-edit]`.
