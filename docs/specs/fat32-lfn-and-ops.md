# Especificación: Escritura VFAT LFN + `rename` y `truncate` en FAT32/VFS (Linux + Windows)

## 1. Referencias verificadas (`../refs/`)
- **FAT32 / VFAT Long File Names (Linux)**:
  - `/home/pep/Projects/refs/linux/include/uapi/linux/msdos_fs.h:186-195`: `struct msdos_dir_slot` (32 bytes).
  - `/home/pep/Projects/refs/linux/fs/fat/fat.h:241-250`: `fat_checksum(const __u8 *name)` (`s = ((s << 7) | (s >> 1)) + name[i]`).
  - `/home/pep/Projects/refs/linux/fs/fat/fat_test.c:13-21`: vectores KUnit verificados (`"VMLINUX    "` → `44`, `"README  TXT"` → `115`, `"ABCDEFGHA  "` → `98`).
  - `/home/pep/Projects/refs/linux/fs/fat/namei_vfat.c:620-649`: orden físico inverso de entradas LFN (`nr_slots` .. `1`), máscara `0x40` en `slots[0].id`, atributo `ATTR_EXT = 0x0F`, terminador UTF-16LE `0x0000` y relleno `0xFFFF`.
- **Syscalls Linux `x86_64`**:
  - `/home/pep/Projects/refs/linux/arch/x86/entry/syscalls/syscall_64.tbl:88,89,94,276,328`:
    - `truncate` = `76`, `ftruncate` = `77`, `rename` = `82`, `renameat` = `264`, `renameat2` = `316`.
  - `/home/pep/Projects/refs/linux/include/uapi/linux/fs.h`: `RENAME_NOREPLACE = 1 << 0`.
- **APIs Win32 (`kernel32.dll`)**:
  - `/home/pep/Projects/refs/wine/include/winbase.h:1676,2272,2421,2437`:
    - `BOOL WINAPI CreateDirectoryA(LPCSTR lpPathName, LPSECURITY_ATTRIBUTES lpSecurityAttributes)`
    - `BOOL WINAPI MoveFileA(LPCSTR lpExistingFileName, LPCSTR lpNewFileName)`
    - `DWORD WINAPI SetFilePointer(HANDLE hFile, LONG lDistanceToMove, LPLONG lpDistanceToMoveHigh, DWORD dwMoveMethod)` (`FILE_BEGIN = 0`, `FILE_CURRENT = 1`, `FILE_END = 2`, `INVALID_SET_FILE_POINTER = 0xFFFFFFFF`)
    - `BOOL WINAPI SetEndOfFile(HANDLE hFile)`

## 2. Estructuras y layout en disco (VFAT LFN)
Cada entrada de directorio FAT32 mide **32 bytes**:
- **Slot LFN (`struct msdos_dir_slot`, 32 bytes)**:
  - `+0` (`u8`): `id` (`seq` `1..=20`; la última entrada lógica, escrita primera en disco, lleva `seq | 0x40`).
  - `+1..+11` (`[u8; 10]`): `name0_4` (5 unidades UTF-16LE).
  - `+11` (`u8`): `attr = 0x0F` (`ATTR_LFN`).
  - `+12` (`u8`): `reserved = 0`.
  - `+13` (`u8`): `alias_checksum` sobre los 11 bytes del alias corto 8.3 asociado.
  - `+14..+26` (`[u8; 12]`): `name5_10` (6 unidades UTF-16LE).
  - `+26..+28` (`u16` LE): `start = 0`.
  - `+28..+32` (`[u8; 4]`): `name11_12` (2 unidades UTF-16LE).
- **Regla de emisión**:
  - Nombres 8.3 estrictos en mayúsculas ASCII sin espacios ni puntos múltiples (p. ej. `WIN32.TXT`) ocupan **1 slot** (solo 8.3).
  - Cualquier otro nombre válido (hasta 255 caracteres ASCII/UTF-8 BMP sin `/`, `\0`, `:`, `*`, `?`, `"`, `<`, `>`, `|`, ni vacío/solo puntos/espacios finales), incluyendo nombres con minúsculas, espacios o longitud > 8.3 (p. ej. `Program Files`, `MiApp`, `config.json.tmp`, `config.json`), genera `ceil(chars / 13)` slots LFN seguidos de **1 slot 8.3 alias único** (`BASEN~1.EXT`, `BASEN~2.EXT`, ..., verificado sin colisión dentro del directorio padre).
- **Inserción y borrado multi-cluster**:
  - El directorio se carga/extiende sobre su cadena completa de clusters para encontrar `N` slots contiguos libres (`0x00` o `0xE5`), permitiendo secuencias LFN que crucen fronteras de cluster y asegurando que `remove_entry` y `rename` marquen `0xE5` en **todos** los slots LFN asociados incluso si cruzan de un cluster al siguiente.

## 3. Semántica de `rename` y `truncate` en `kernel/src/fs/`
- **`fs::rename(old_path, new_path, replace_existing: bool)`**:
  - Prohibido renombrar puntos de montaje (`/`, `/dev`, `/tmp`, `/c`) o mover un directorio dentro de un subdirectorio propio (`InvalidArgument`).
  - Si `old` y `new` pertenecen a backends incompatibles (p. ej. `/tmp` ↔ `/c`), retorna `Err(KernelError::NotSupported)` (`-EXDEV` en Linux). (`/c` y `/` comparten el mismo volumen FAT32, por lo que `rename` entre ellos o dentro de `/c` es O(1)).
  - En FAT32: preserva `first_cluster` y `size` sin copiar bloques de datos; si el destino existe:
    - Si `!replace_existing`: retorna `Err(KernelError::AlreadyExists)`.
    - Si `replace_existing`: exige que ambos sean archivos o ambos sean directorios (y el destino esté vacío), elimina el destino liberando sus clusters, inserta la nueva entrada apuntando al `first_cluster` original, actualiza `..` si es directorio movido de padre, y borra únicamente los slots de directorio del origen.
  - En `TmpFs` (`/tmp`): actualiza la entrada (y prefijos de hijos si es directorio) en memoria respetando `replace_existing`.
- **`fs::truncate_path(path, new_len: u64)` y `KernelObject::truncate(&self, new_len: u64)`**:
  - En un handle abierto (`FileObject::truncate`): exige `self.writable` (`PermissionDenied` si solo lectura), redimensiona el buffer con `0x00` si crece o recorta si achica **sin** alterar `cursor`, y sincroniza a FAT32 si es persistente.
  - Por ruta (`fs::truncate_path`): abre/localiza el archivo regular en `TmpFs` o `FAT32` (error `InvalidArgument` si es directorio o `/dev`), redimensiona a `new_len` y persiste.

## 4. Números de syscall, convenciones y errores por personalidad

### 4.1. Linux (`subsystems/linux/src/syscall.rs`)
| Nº (`RAX`) | Nombre | Parámetros (`RDI, RSI, RDX, R10, R8`) | Semántica y errores |
| :--- | :--- | :--- | :--- |
| `76` | `truncate` | `(path_ptr, length: i64)` | `length < 0` → `-EINVAL`; redimensiona archivo en `path`. |
| `77` | `ftruncate` | `(fd, length: i64)` | `length < 0` → `-EINVAL`; requiere FD abierto con permiso de escritura (`-EBADF` / `-EINVAL` si solo lectura). |
| `82` | `rename` | `(old_ptr, new_ptr)` | `replace_existing = true`. Cross-mount → `-EXDEV` (`18`). |
| `264` | `renameat` | `(olddfd, old_ptr, newdfd, new_ptr)` | Soporta `AT_FDCWD (-100)` o rutas absolutas; `replace_existing = true`. |
| `316` | `renameat2` | `(olddfd, old_ptr, newdfd, new_ptr, flags)` | `flags == 0` (`replace = true`), `flags == RENAME_NOREPLACE (1)` (`replace = false`, `-EEXIST` si existe); otros flags → `-EINVAL`. |

### 4.2. Windows (`subsystems/windows/`, `kernel32.dll`)
| Función `kernel32.dll` | SSN | Stub | Parámetros Win64 (`RCX, RDX, R8, R9`) | Retorno |
| :--- | :--- | :--- | :--- | :--- |
| `CreateDirectoryA` | `0x1038` | `0x5D0` | `RCX = lpPathName`, `RDX = lpSecurityAttributes` | `1` (`TRUE`) o `0` (`FALSE`) |
| `MoveFileA` | `0x1039` | `0x5E0` | `RCX = lpExistingFileName`, `RDX = lpNewFileName` | `replace_existing = false`; `1` (`TRUE`) o `0` (`FALSE`) |
| `SetFilePointer` | `0x103A` | `0x5F0` | `RCX = hFile`, `RDX = lDist (i32)`, `R8 = lpDistHigh`, `R9 = dwMethod (0/1/2)` | Nuevo offset bajo `u32` (y alto en `*lpDistHigh` si `!= NULL`), o `0xFFFFFFFF` en error |
| `SetEndOfFile` | `0x103B` | `0x600` | `RCX = hFile` | Consulta offset actual del handle y trunca a ese tamaño; `1` (`TRUE`) o `0` (`FALSE`) |

## 5. Seguridad y casos borde
- Cero `.unwrap()` / `.expect()` / `panic!()` en FAT32, VFS y syscalls.
- Límite de tamaño de archivo en FAT32/RAM acotado con `u32::try_from` / `usize::try_from` evitando desbordamientos aritméticos (`OutOfMemory` / `-EFBIG`).
- En `SetFilePointer`, si `lpDistanceToMoveHigh != 0`, se lee la parte alta de 32 bits con `copy_from_user` para formar un desplazamiento con signo de 64 bits y se escribe la nueva parte alta con `copy_to_user`.
- `remove_entry` sobre un directorio no vacío retorna siempre `KernelError::Busy` (`-ENOTEMPTY` en Linux).

## 6. Plan de prueba
1. **Unit tests en host**: validación de vectores KUnit de `fat_checksum` y generación de slots VFAT LFN / alias `~1`.
2. **Prueba end-to-end en QEMU headless + `mtools` en host**:
   - **Windows (`win32_app.exe`)**: `CreateDirectoryA("C:\\Program Files\\RoketDemo")`, crea `C:\Program Files\RoketDemo\config.json.tmp` (nombre largo con múltiples puntos y minúsculas), escribe 32 bytes, usa `SetFilePointer(..., 19, NULL, FILE_BEGIN)` + `SetEndOfFile` para truncarlo a `{"app":"roket-v1"}\n` (19 bytes), y lo renombra con `MoveFileA` a `C:\Program Files\RoketDemo\config.json`.
   - **Linux (`c_app.elf` y `roket-sh.elf`)**: prueba `renameat2(RENAME_NOREPLACE)` + `rename` + `ftruncate` + `mv`, entra a `cd "/c/Program Files/RoketDemo"` (o `cat`) y lee `config.json` creado desde Windows.
   - **Host (`mdir` / `mtype`)**: verifica `::/c/Program Files/RoketDemo/config.json` directamente sobre `build/roket-uefi.img` tras apagar QEMU.
