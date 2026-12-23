# `subsystems/macos/`

Personalidad ABI básica de macOS (`x86_64`, `Mach-O`) enfocada en binarios CLI.

## Responsabilidades
- Cargador `Mach-O` 64-bit (`LC_SEGMENT_64`, `LC_MAIN`/`LC_UNIXTHREAD`, `LC_LOAD_DYLINKER`).
- Traducción de clases de syscalls Darwin/XNU (`0x2000000` BSD, `0x1000000` Mach traps mínimas) sobre las primitivas neutras de `kernel/`.
- Mapeo de errores BSD (CF=1 en `RFLAGS`) y convenciones mínimas de proceso/stack de XNU.

> Toda syscall o load command soportado aquí requiere su especificación previa en `docs/specs/`.
