# `docs/specs/`

Contratos verificados de syscalls, formatos binarios y estructuras internas de ABI.

> Ninguna syscall ni estructura de Linux, Windows o macOS se implementa en `subsystems/` sin una especificación breve previa aquí.

## Convención de nombres
- `linux-<nombre>.md` (ej. `linux-sys-write.md`, `linux-elf64-loader.md`)
- `windows-<nombre>.md` (ej. `windows-nt-write-file.md`, `windows-teb-peb.md`)
- `macos-<nombre>.md` (ej. `macos-bsd-write.md`, `macos-macho-loader.md`)
- `kernel-<nombre>.md` (ej. `kernel-handle-table.md`, `kernel-vma.md`)

## Secciones mínimas por especificación
1. **Fuente de referencia** (archivo y símbolo en Wine/ReactOS/Linux/Darling/XNU o análisis Ghidra).
2. **Firma y convención de llamada** (registros, stack, `shadow space`, `repr(C)`).
3. **Estructuras y offsets verificados** (`size_of` y `offset_of` esperados).
4. **Semántica, flags y valores de retorno / errores** (`-errno`, `NTSTATUS`, `CF`).
5. **Casos borde y seguridad** (validación de punteros de usuario, límites de buffer).
6. **Mapeo a primitivas de `kernel/`** y **criterio de prueba en QEMU**.
