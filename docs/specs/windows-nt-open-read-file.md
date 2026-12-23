# Especificación: Windows `NtOpenFile` y `NtReadFile` (`x86_64`)

## 1. Referencias verificadas
- `../refs/wine/include/winternl.h`:
  - `UNICODE_STRING64` (líneas 680-685, `size_of == 16`)
  - `OBJECT_ATTRIBUTES` (líneas 2702-2709, `size_of == 48` en x64)
  - `NtOpenFile` (línea 4909), `NtReadFile` (línea 4980)
- `../refs/wine/include/ntstatus.h`:
  - `STATUS_SUCCESS = 0x00000000` (línea 91)
  - `STATUS_END_OF_FILE = 0xC0000011` (línea 295)
  - `STATUS_OBJECT_NAME_NOT_FOUND = 0xC0000034` (línea 330)

## 2. Números de syscall (SSNs Win10/11 x64) y parámetros
1. **`NtReadFile` (`RAX = 0x0006`)**:
   - `R10 = FileHandle`, `[RSP+0x28] = IoStatusBlock`, `[RSP+0x30] = Buffer`, `[RSP+0x38] = Length`.
   - Traduce `HANDLE` (`handle >> 2`) a `HandleId` neutro, lee vía `ObjectTable::get(id, Rights::READ)`, copia al usuario con `copy_to_user` y rellena `IO_STATUS_BLOCK { Status, Information }`.
   - Si `read` retorna `0` bytes con `Length > 0`, devuelve `STATUS_END_OF_FILE` (`0xC0000011`).
2. **`NtOpenFile` (`RAX = 0x0033`)**:
   - `R10 = FileHandleOut (*mut HANDLE)`, `RDX = DesiredAccess`, `R8 = ObjectAttributes (*const OBJECT_ATTRIBUTES)`, `R9 = IoStatusBlock`.
   - Lee `OBJECT_ATTRIBUTES` (`offset_of(object_name) == 16`) y `UNICODE_STRING64` (`offset_of(buffer) == 8`) vía `copy_from_user`.
   - Decodifica UTF-16LE a ruta neutra (remueve prefijo `\??\C:` o `\??\` y normaliza `\` -> `/`), abre el archivo en el VFS neutro, inserta `FileObject` en `ObjectTable` y devuelve `HANDLE = kernel_handle << 2` en `*FileHandleOut`.

## 3. Plan de prueba en QEMU
- `userland/tests/windows/hello_win.c` abre `L"\\??\\C:\\boot\\limine\\limine.conf"` con `NtOpenFile`, lee su contenido con `NtReadFile`, verifica `"roket"` y cierra el `HANDLE` con `NtClose`.
