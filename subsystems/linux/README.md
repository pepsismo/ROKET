# `subsystems/linux/`

Personalidad ABI de Linux (`x86_64`, System V AMD64) construida sobre las primitivas neutras de `kernel/`.

## Responsabilidades
- Cargador de ejecutables `ELF64` (segmentos `PT_LOAD`, `PT_INTERP`, `PT_TLS`, vector auxiliar `auxv` y stack inicial).
- Tabla y despacho de syscalls Linux/POSIX (`RAX` número, argumentos en `RDI, RSI, RDX, R10, R8, R9`).
- Mapeo de descriptores de archivo (`FD`), señales básicas y códigos `-errno` sobre los objetos internos del núcleo.

> Toda syscall o estructura implementada aquí requiere su especificación previa en `docs/specs/`.
