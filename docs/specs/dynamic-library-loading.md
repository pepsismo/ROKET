# Especificación: Carga Dinámica de Librerías (`.dll` PE32+, `PT_INTERP`/`.so` ELF64, `LC_LOAD_DYLIB` `.dylib` Mach-O)

## 1. Referencias verificadas (`../refs/`)
- **Windows PE32+**:
  - `/home/pep/Projects/refs/wine/include/winnt.h`: `IMAGE_FILE_DLL` (`0x2000`), `IMAGE_DIRECTORY_ENTRY_EXPORT` (`0`), `IMAGE_EXPORT_DIRECTORY` (40 bytes), `IMAGE_IMPORT_DESCRIPTOR` (20 bytes), `IMAGE_ORDINAL_FLAG64` (`0x8000_0000_0000_0000`).
- **Linux ELF64**:
  - `/home/pep/Projects/refs/linux/include/uapi/linux/elf.h`: `ET_DYN` (`3`), `PT_DYNAMIC` (`2`), `PT_INTERP` (`3`), `DT_NEEDED` (`1`), `DT_PLTRELSZ` (`2`), `DT_STRTAB` (`5`), `DT_SYMTAB` (`6`), `DT_RELA` (`7`), `DT_RELASZ` (`8`), `DT_SYMENT` (`11`), `DT_JMPREL` (`23`), `R_X86_64_64` (`1`), `R_X86_64_GLOB_DAT` (`6`), `R_X86_64_JUMP_SLOT` (`7`), `R_X86_64_RELATIVE` (`8`).
  - `/home/pep/Projects/refs/linux/include/uapi/linux/auxvec.h`: `AT_NULL` (`0`), `AT_PHDR` (`3`), `AT_PHENT` (`4`), `AT_PHNUM` (`5`), `AT_PAGESZ` (`6`), `AT_BASE` (`7`), `AT_ENTRY` (`9`).
- **macOS Mach-O 64-bit**:
  - `/home/pep/Projects/refs/xnu/EXTERNAL_HEADERS/mach-o/loader.h`: `MH_EXECUTE` (`2`), `MH_DYLIB` (`6`), `LC_SYMTAB` (`0x02`), `LC_DYSYMTAB` (`0x0B`), `LC_LOAD_DYLIB` (`0x0C`), `LC_ID_DYLIB` (`0x0D`), `struct section_64` (80 bytes), `SECTION_TYPE` (`0x0000_00FF`), `S_NON_LAZY_SYMBOL_POINTERS` (`0x06`), `struct dylib_command` (24-byte cabecera + string), `struct symtab_command` (24 bytes), `struct dysymtab_command` (80 bytes).
  - `/home/pep/Projects/refs/xnu/EXTERNAL_HEADERS/mach-o/nlist.h`: `struct nlist_64` (16 bytes), `N_STAB` (`0xE0`), `N_TYPE` (`0x0E`), `N_EXT` (`0x01`), `N_UNDF` (`0x00`), `N_SECT` (`0x0E`).

## 2. Convención de carga y mapa virtual de usuario (sin colisiones)
| Región / Personalidad | Rango virtual (`x86_64` CPL3) | Notas |
| :--- | :--- | :--- |
| Linux `ET_EXEC` / `ET_DYN` PIE | `0x0000_0000_0040_1000` / `0x0000_0000_4000_0000` | Binario principal ELF64 |
| Linux `.so` (`DT_NEEDED`) | `0x0000_0000_6000_0000 + slot * 0x0100_0000` | Mapeadas por `/boot/ld-roket.so` con `mmap` + `mprotect` (W^X) |
| Linux `PT_INTERP` | `0x0000_7FFF_B000_0000` | Intérprete dinámico `ET_DYN` (`/boot/ld-roket.so`), `AT_BASE` |
| macOS `MH_EXECUTE` | `0x0000_0001_0000_0000` | `__TEXT` RX + `__DATA` RW (`__got`) |
| macOS `MH_DYLIB` | `0x0000_0001_2000_0000 + slot * 0x1000_0000` | Librerías `.dylib` (`LC_LOAD_DYLIB`) |
| Windows `.exe` PE32+ | `0x0000_0002_0000_0000` | Relocalizado vía `.reloc` |
| Windows `.dll` PE32+ | `0x0000_0003_0000_0000 + slot * 0x1000_0000` | DLLs externas (`/boot/<dll>`) + `IMAGE_EXPORT_DIRECTORY` |

## 3. Estructuras ABI y offsets verificados (`#[repr(C)]`)
- **`ImageExportDirectory`** (40 bytes, `subsystems/windows/src/pe32plus.rs`):
  - `base`: `+16` (`u32`), `number_of_functions`: `+20` (`u32`), `number_of_names`: `+24` (`u32`), `address_of_functions`: `+28` (`u32`), `address_of_names`: `+32` (`u32`), `address_of_name_ordinals`: `+36` (`u32`).
- **`Section64`** (80 bytes, `subsystems/macos/src/macho64.rs`):
  - `sectname`: `+0` (`[u8; 16]`), `segname`: `+16` (`[u8; 16]`), `addr`: `+32` (`u64`), `size`: `+40` (`u64`), `flags`: `+64` (`u32`), `reserved1`: `+68` (`u32`, índice inicial en la tabla de símbolos indirectos).
- **`DylibCommand`** (24 bytes fijos + ruta NUL-terminated):
  - `cmd`: `+0`, `cmdsize`: `+4`, `name_offset`: `+8` (`u32`).
- **`SymtabCommand`** (24 bytes):
  - `symoff`: `+8` (`u32`), `nsyms`: `+12` (`u32`), `stroff`: `+16` (`u32`), `strsize`: `+20` (`u32`).
- **`DysymtabCommand`** (80 bytes):
  - `indirectsymoff`: `+56` (`u32`), `nindirectsyms`: `+60` (`u32`).
- **`Nlist64`** (16 bytes):
  - `n_strx`: `+0` (`u32`), `n_type`: `+4` (`u8`), `n_sect`: `+5` (`u8`), `n_desc`: `+6` (`u16`), `n_value`: `+8` (`u64`).

## 4. Semántica y resolución de símbolos
- **Windows**: `resolve_iat_with_loader` resuelve primero las DLLs del sistema (`ntdll.dll`, `kernel32.dll`, `user32.dll`, `gdi32.dll`, `ws2_32.dll`); para cualquier otra DLL invoca el callback neutro de carga desde VFS (`/boot/<name>`), mapea con W^X, aplica `.reloc`, resuelve imports de la DLL y busca cada thunk en `IMAGE_EXPORT_DIRECTORY` por nombre ASCII o por ordinal (`ordinal - Base`).
- **Linux**: Si el ELF64 contiene `PT_INTERP`, el cargador mapea también el intérprete `ET_DYN` en `0x7FFF_B000_0000`, aplica sus `R_X86_64_RELATIVE`, escribe `AT_PHDR`/`AT_PHENT`/`AT_PHNUM`/`AT_BASE`/`AT_ENTRY` en `auxv` y arranca Ring 3 en el `e_entry` del intérprete (`ld-roket.so`), el cual abre cada `DT_NEEDED` en `/boot/`, mapea segmentos respetando W^X (`mprotect`), resuelve `.dynsym` (`R_X86_64_GLOB_DAT`, `R_X86_64_JUMP_SLOT`, `R_X86_64_64`) y salta a `AT_ENTRY`.
- **macOS**: `parse_macho64_with_bias` soporta `MH_EXECUTE` (`2`) y `MH_DYLIB` (`6`), registrando hasta 4 rutas `LC_LOAD_DYLIB`, secciones `S_NON_LAZY_SYMBOL_POINTERS` (`__DATA,__got`), `LC_SYMTAB` y `LC_DYSYMTAB`. `bind_dylib_imports` recorre cada puntero de 64 bits de `__got`, obtiene su índice indirecto en `LC_DYSYMTAB` -> nombre en `LC_SYMTAB`, busca el símbolo definido externo (`(n_type & N_STAB) == 0 && (n_type & N_TYPE) == N_SECT && (n_type & N_EXT) != 0`) en las `MH_DYLIB` cargadas y escribe la dirección resuelta en `__got`.

## 5. Seguridad y casos borde
- Prohibido `.unwrap()` / `.expect()` / `panic!()` en todos los parsers (`pe32plus.rs`, `elf64.rs`, `macho64.rs`); toda suma de offsets usa `checked_add`/`checked_mul` contra `image.len()` y `USER_MAX_ADDR`.
- Se rechazan segmentos que violen **W^X** (`PermissionDenied`) tanto en ejecutables como en `.dll`, `.so` y `.dylib`.
- Símbolos o librerías inexistentes fallan limpiamente con `HostError::NotFound` / `HostError::NotSupported`.

## 6. Mapeo a `kernel/`
- `kernel/` permanece 100% libre de tipos `ELF`/`PE`/`Mach-O`: solo lee bytes de archivos desde `fs::fat32::read_file`, mapea `LoadSegment`/`BinarySegment` neutros con `map_neutral_segment` y provee callbacks neutros de lectura/escritura sobre la tabla de páginas del nuevo proceso (`Pml4ImageMemory`).

## 7. Plan de prueba en QEMU headless
- **Windows**: `/boot/win32_app.exe` importa `roket_dll_mix` desde `/boot/roket_ext.dll` (que a su vez importa `GetCurrentProcessId` de `kernel32.dll`) -> `[TEST:win32-k32] PASS (kernel32.dll+roket_ext.dll Heap+CreateFileA+ReadFile+Sleep+DLL)`.
- **Linux**: `/boot/dyn_app.elf` (`PT_INTERP = /boot/ld-roket.so`, `DT_NEEDED = libroket.so`) invoca `roket_so_compute(21, 21)` vía PLT/GOT -> `[TEST:linux-dyn] PASS (PT_INTERP+ld-roket.so+libroket.so+PLT/GOT)`.
- **macOS**: `/boot/mac_app.macho` (`LC_LOAD_DYLIB = /boot/libroket.dylib`) invoca `roket_dylib_compute(7, 8)` vía `__DATA,__got` (`S_NON_LAZY_SYMBOL_POINTERS`) -> `[TEST:macos-c] PASS (c-macho64+dylib+data-bss+stat64+lseek+tcp-http+fork-exec-linux)`.
