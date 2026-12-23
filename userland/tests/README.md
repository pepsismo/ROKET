# `userland/tests/`

Binarios mínimos de prueba (C, Rust `no_std` y ensamblador NASM) para validar cada personalidad dentro de QEMU.

## Organización prevista
- `linux/`: binarios `ELF64` estáticos mínimos (`exit`, `write`, `mmap`, etc.).
- `windows/`: binarios `PE32+` compilados con `x86_64-w64-mingw32-gcc` o Rust `x86_64-pc-windows-gnu` para probar cargador PE y syscalls NT.
- `macos/`: binarios `Mach-O` CLI mínimos de prueba para el cargador Darwin.

Cada binario debe emitir un marcador determinístico verificable en la salida serial de QEMU.
