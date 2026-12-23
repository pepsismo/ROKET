# Especificación: Relocalizaciones Base (`.reloc`) y Resolución de IAT en `PE32+`

## 1. Referencias verificadas
- `../refs/wine/include/winnt.h`:
  - `IMAGE_DIRECTORY_ENTRY_IMPORT = 1` (línea 3562)
  - `IMAGE_DIRECTORY_ENTRY_BASERELOC = 5` (línea 3566)
  - `IMAGE_IMPORT_DESCRIPTOR` (`size_of == 20`, líneas 4017-4033)
  - `IMAGE_ORDINAL_FLAG64 = 0x8000_0000_0000_0000` (línea 4035)
  - `IMAGE_BASE_RELOCATION` (`size_of == 8`, líneas 4071-4076)
  - `IMAGE_REL_BASED_ABSOLUTE = 0` (línea 4117), `IMAGE_REL_BASED_DIR64 = 10` (línea 4131)

## 2. Relocalizaciones Base (`DataDirectory[5]`)
- Si la imagen se carga en `actual_base != preferred_image_base`, se calcula `delta = actual_base.wrapping_sub(preferred_image_base)`.
- Se recorren bloques `IMAGE_BASE_RELOCATION { virtual_address: u32, size_of_block: u32 }` dentro del rango del directorio `.reloc`:
  - `size_of_block < 8` o fuera de límites -> error `InvalidArgument`.
  - Cada entrada `u16` en el bloque codifica `type = entry >> 12`, `offset = entry & 0x0FFF`.
  - `IMAGE_REL_BASED_ABSOLUTE (0)`: padding, ignorar.
  - `IMAGE_REL_BASED_DIR64 (10)`: sumar `delta` al `u64` en `actual_base + virtual_address + offset`.
  - Otros tipos no soportados -> `NotSupported`.

## 3. Resolución de IAT (`DataDirectory[1]`) y página stub de `ntdll.dll`
- Se recorre el arreglo de `IMAGE_IMPORT_DESCRIPTOR` hasta un descriptor nulo (`name == 0 && first_thunk == 0`).
- Para cada descriptor:
  - Leer nombre de DLL en `actual_base + desc.name`.
  - Recorrer `OriginalFirstThunk` (o `FirstThunk` si `OriginalFirstThunk == 0`) hasta thunk `0`.
  - Leer `IMAGE_IMPORT_BY_NAME.Name` en `actual_base + thunk + 2`.
  - Resolver funciones de `ntdll.dll` (`NtReadFile`, `NtWriteFile`, `NtClose`, `NtAllocateVirtualMemory`, `NtTerminateProcess`, `NtOpenFile`) contra una página de stubs Ring 3 (`RX`, `PRESENT | USER`) donde cada entrada ejecuta `mov r10, rcx; mov eax, SSN; syscall; ret`.
  - Escribir la dirección virtual del stub en `FirstThunk[i]`.

## 4. Plan de prueba
- Unit tests de host en `roket-windows` verificando layout (`size_of`/`offset_of!`) y aplicación de relocalizaciones `DIR64`.
- Compilar `hello_win.exe` enlazado contra una import library real `libntdll.a` (`dlltool` + `ntdll.def`) con `-Wl,--dynamicbase,--high-entropy-va`, cargarlo en una base relocalizada distinta a `ImageBase` en `roket`, aplicar `.reloc` + resolver IAT y verificar ejecución completa en QEMU.
