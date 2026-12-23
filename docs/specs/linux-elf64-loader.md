# Especificación: Cargador Linux ELF64 (`subsystems/linux`)

## 1. Referencias verificadas
- `../refs/linux/include/uapi/linux/elf.h`:
  - `Elf64_Ehdr` (líneas 234-249), `Elf64_Phdr` (líneas 268-277)
  - `PT_LOAD = 1` (línea 29)
  - `ET_EXEC = 2`, `ET_DYN = 3` (líneas 74-75)
  - `PF_R = 0x4`, `PF_W = 0x2`, `PF_X = 0x1` (líneas 253-255)
  - `ELFCLASS64 = 2`, `ELFDATA2LSB = 1` (líneas 371, 375)
- `../refs/linux/include/uapi/linux/elf-em.h`:
  - `EM_X86_64 = 62` (línea 31)

## 2. Convención y formato binario
- Formato: `ELF64`, little-endian (`ELFDATA2LSB`), arquitectura `EM_X86_64` (`62`).
- Magia obligatoria en `e_ident[0..4]`: `[0x7F, b'E', b'L', b'F']`.
- Tipos soportados en esta fase: `ET_EXEC` (`2`). (`ET_DYN` / PIE con relocaciones se deja explícitamente rechazado con `UnsupportedType` hasta implementar relocaciones dinámicas).

## 3. Estructuras ABI y offsets verificados
### `Elf64Ehdr` (`#[repr(C)]`, `size_of == 64`)
- `e_ident: [u8; 16]` (offset `0`)
- `e_type: u16` (offset `16`)
- `e_machine: u16` (offset `18`)
- `e_version: u32` (offset `20`)
- `e_entry: u64` (offset `24`)
- `e_phoff: u64` (offset `32`)
- `e_shoff: u64` (offset `40`)
- `e_flags: u32` (offset `48`)
- `e_ehsize: u16` (offset `52`)
- `e_phentsize: u16` (offset `54`)
- `e_phnum: u16` (offset `56`)
- `e_shentsize: u16` (offset `58`)
- `e_shnum: u16` (offset `60`)
- `e_shstrndx: u16` (offset `62`)

### `Elf64Phdr` (`#[repr(C)]`, `size_of == 56`)
- `p_type: u32` (offset `0`)
- `p_flags: u32` (offset `4`)
- `p_offset: u64` (offset `8`)
- `p_vaddr: u64` (offset `16`)
- `p_paddr: u64` (offset `24`)
- `p_filesz: u64` (offset `32`)
- `p_memsz: u64` (offset `40`)
- `p_align: u64` (offset `48`)

## 4. Semántica, flags y errores
- Se procesan todos los program headers con `p_type == PT_LOAD` (`1`) y `p_memsz > 0`.
- Para cada segmento `PT_LOAD`:
  - El rango `[p_offset, p_offset + p_filesz)` debe existir dentro del archivo fuente.
  - `p_filesz <= p_memsz`.
  - `[p_vaddr, p_vaddr + p_memsz)` debe permanecer estrictamente en espacio de usuario (`< USER_MAX_ADDR`).
  - Se copian `p_filesz` bytes desde el binario; el resto `p_memsz - p_filesz` (`.bss`) queda en cero.
  - Permisos: `PF_R`/`PF_W`/`PF_X` se mapean a permisos neutros del núcleo respetando **W^X** (un segmento simultáneamente `PF_W | PF_X` se rechaza con error).
- `e_entry` debe pertenecer al espacio de usuario y estar cubierto por algún segmento `PT_LOAD` ejecutable.

## 5. Seguridad y casos borde
- Prohibido `.unwrap()`, `.expect()`, `panic!()` o indexación sin chequeo.
- Verificar aritmética con `checked_add` / `checked_mul` en `e_phoff + e_phnum * e_phentsize`, `p_offset + p_filesz`, `p_vaddr + p_memsz`.
- Validar `e_phentsize == 56` y `e_ehsize >= 64`.
- Lectura de cabeceras mediante copias alineadas seguras (`read_unaligned` o `from_le_bytes`), sin castear referencias sin validar alineación.

## 6. Mapeo a `kernel/`
- `AddressSpace` / `paging::create_user_pml4` + `paging::map_page_in` + `frame::alloc_zeroed_frame`.
- `syscall::enter_user_mode` para entrar en Ring 3 en `e_entry` con stack de usuario mapeado (`RW+NX`).

## 7. Plan de prueba en QEMU
- Compilar un binario real estático `ELF64` en `userland/tests/linux/hello.S` (`hello.elf`), empaquetarlo como módulo Limine en `/boot/hello.elf`, cargarlo y ejecutarlo en Ring 3.
- Marcadores esperados por `COM1`: `[TEST:linux-elf] PASS` (impreso por el propio binario vía `sys_write(1, ...)`) y `[TEST:linux-exec] PASS (exit=0)`.
