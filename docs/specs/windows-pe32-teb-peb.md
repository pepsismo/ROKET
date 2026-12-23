# Especificación: Cargador Windows PE32+ y `TEB`/`PEB` (`subsystems/windows`)

## 1. Referencias verificadas
- `../refs/wine/include/winnt.h`:
  - `IMAGE_DOS_SIGNATURE = 0x5A4D` (`"MZ"`, línea 3356)
  - `IMAGE_NT_SIGNATURE = 0x00004550` (`"PE\0\0"`, línea 3361)
  - `IMAGE_FILE_MACHINE_AMD64 = 0x8664` (línea 3509)
  - `IMAGE_NT_OPTIONAL_HDR64_MAGIC = 0x020B` (línea 3535)
  - `IMAGE_SCN_MEM_EXECUTE = 0x20000000`, `IMAGE_SCN_MEM_READ = 0x40000000`, `IMAGE_SCN_MEM_WRITE = 0x80000000` (líneas 3797-3799)
- `../refs/wine/include/winternl.h`:
  - `PEB64` (líneas 950-975): `ImageBaseAddress` (`0x10`), `LdrData` (`0x18`), `ProcessParameters` (`0x20`), `ProcessHeap` (`0x30`)
  - `TEB64` (líneas 1182-1200): `Tib.StackBase` (`0x08`), `Tib.StackLimit` (`0x10`), `Tib.Self` (`0x30`), `ClientId` (`0x40`), `Peb` (`0x60`), `LastErrorValue` (`0x68`)

## 2. Estructuras PE32+ y tamaños verificados (`#[repr(C)]`)
- `ImageDosHeader` (`size_of == 64`): `e_magic` (`0x00`), `e_lfanew` (`0x3C`)
- `ImageFileHeader` (`size_of == 20`): `machine` (`0x00`), `number_of_sections` (`0x02`), `size_of_optional_header` (`0x10`)
- `ImageOptionalHeader64` (`size_of == 240` con `16` data directories): `magic` (`0x00`), `address_of_entry_point` (`0x10`), `image_base` (`0x18`), `section_alignment` (`0x20`), `size_of_image` (`0x38`), `size_of_headers` (`0x3C`)
- `ImageSectionHeader` (`size_of == 40`): `name` (`0x00`), `virtual_size` (`0x08`), `virtual_address` (`0x0C`), `size_of_raw_data` (`0x10`), `pointer_to_raw_data` (`0x14`), `characteristics` (`0x24`)

## 3. Semántica de carga PE32+
- Validar `"MZ"` -> `e_lfanew` dentro del archivo -> `"PE\0\0"` -> `Machine == 0x8664` -> `Magic == 0x020B`.
- Mapear encabezados (`SizeOfHeaders`, `RO+NX`) en `ImageBase` y cada sección en `ImageBase + VirtualAddress` con `memsz = max(VirtualSize, SizeOfRawData)` y zero-fill del resto.
- Respetar W^X: rechazar secciones con `IMAGE_SCN_MEM_WRITE | IMAGE_SCN_MEM_EXECUTE` simultáneos.
- Punto de entrada: `ImageBase + AddressOfEntryPoint` (validado dentro de espacio de usuario `< USER_MAX_ADDR`).
- Mapear `PEB64` (4 KiB, `RW+NX`) y `TEB64` (4 KiB, `RW+NX`) en espacio de usuario, inicializando `TEB.Self = teb_addr`, `TEB.Peb = peb_addr`, `TEB.StackBase`, `TEB.StackLimit`, `TEB.ClientId` y `PEB.ImageBaseAddress = image_base`.
- Configurar `GS_BASE = teb_addr` al entrar en Ring 3 (`swapgs` mantiene `&PerCpu` en `KERNEL_GS_BASE`).

## 4. Convención de entrada Win64 (`extern "win64"`)
- Al saltar a `_start` del `.exe`, `RSP` reserva 32 bytes de *shadow space* y queda alineado a 16 bytes (o 16n - 8 simulando `call`).

## 5. Plan de prueba en QEMU
- Compilar `userland/tests/windows/hello_win.c` con `/opt/llvm-mingw/bin/x86_64-w64-mingw32-gcc -O2 -nostdlib -e _start -o hello_win.exe`.
- Verificar desde Ring 3 en Windows PE32+: lectura de `gs:[0x30]` (`TEB.Self`), `gs:[0x60]` (`PEB`) y `PEB->ImageBaseAddress`, escritura vía `NtWriteFile`, y salida vía `NtTerminateProcess`.
