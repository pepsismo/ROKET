# `subsystems/windows/`

Personalidad ABI de Windows (`x86_64`, `PE32+` y capa de syscalls NT) diseñada para cooperar con DLLs open source (estilo Wine/ReactOS).

## Responsabilidades
- Cargador `PE32+` (cabeceras DOS/NT/Optional, secciones, relocalizaciones base, resolución de IAT y exportación).
- Gestión de `TEB`/`PEB` mapeados en espacio de usuario y referenciados mediante `GS_BASE` (`swapgs`).
- Object Manager / tabla de `HANDLE`s mapeados a objetos neutros de `kernel/`.
- Despacho de syscalls NT (`Nt*` / `Zw*`), códigos `NTSTATUS` y límites estrictos con convención `extern "win64"` (*shadow space* de 32 bytes).

> Toda estructura NT o syscall implementada aquí requiere su especificación previa en `docs/specs/`.
