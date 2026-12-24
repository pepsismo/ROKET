# Especificación: VFS Híbrido con Tabla de Montajes (`/`, `/c`, `/tmp`, `/dev`) y Unidades Windows (`C:`, `Z:`)

## 1. Referencias verificadas (`../refs/`)
- **Windows / Wine**:
  - `/home/pep/Projects/refs/wine/include/winbase.h:1932`: `UINT WINAPI GetCurrentDirectoryA(UINT nBufferLength, LPSTR lpBuffer)`.
  - `/home/pep/Projects/refs/wine/include/winbase.h:2412`: `BOOL WINAPI SetCurrentDirectoryA(LPCSTR lpPathName)`.
  - `/home/pep/Projects/refs/wine/dlls/ntdll/unix/file.c:2869,4221`: convención `dosdevices` donde `c:` apunta al árbol dedicado de Windows (`windows/system32`, `Program Files`, `Users`) y `z:` apunta a la raíz Unix (`/`).
- **Linux**:
  - `/home/pep/Projects/refs/linux/drivers/char/mem.c`: semántica de nodos de caracteres `/dev/null` (lectura EOF `0`, escritura descarta `len`) y `/dev/zero` (lectura rellena con `0x00`, escritura descarta `len`).

## 2. Tabla de montajes neutra en `kernel/src/fs/`
El VFS neutro resuelve toda ruta normalizada mediante coincidencia por **prefijo más largo** (*longest-prefix match*) sobre una tabla de montajes libre de conceptos de SO:

| Punto de montaje | Backend neutro (`MountBackend`) | Persistencia | Propósito |
| :--- | :--- | :--- | :--- |
| `/dev` | `DevFs` | Virtual (nodos de kernel) | `/dev/null`, `/dev/zero`, `/dev/fb0` (framebuffer `VirtIO-gpu`) |
| `/tmp` | `TmpFs` | RAM volátil | Archivos y subdirectorios temporales compartidos entre personalidades |
| `/c` | `Fat32Subtree("/c")` | Disco `VirtIO-blk` FAT32 | Árbol dedicado para el volumen `C:\` (`Windows`, `Program Files`, `Users`, `Temp`) |
| `/` | `Fat32Root` | Disco `VirtIO-blk` FAT32 | Raíz Unix (`/boot`, `/EFI`, etc.) + síntesis automática de puntos de montaje (`dev`, `tmp`, `c`) |

`kernel/` **no** contiene letras de unidad (`C:`, `Z:`), barras invertidas (`\`) ni prefijos NT (`\??\`).

## 3. Convención de unidades y `cwd` en `subsystems/windows/`
La traducción vive exclusivamente en `subsystems/windows/`:

### 3.1. Traducción DOS / NT → Ruta neutra VFS (`translate_win_path`)
1. Se aceptan separadores `\` y `/`; se normaliza `\` → `/`.
2. Se recorta el prefijo opcional de espacio de objetos NT `/??/` o `//?/`.
3. Si comienza con letra de unidad `<D>:` (`[A-Za-z]:`):
   - `C:` / `c:` → prefijo neutro `/c` (`C:\` → `/c`, `C:\Windows\system.ini` → `/c/Windows/system.ini`).
   - `Z:` / `z:` → prefijo neutro `/` (`Z:\` → `/`, `Z:\boot\limine\limine.conf` → `/boot/limine/limine.conf`, `Z:\tmp\shared.txt` → `/tmp/shared.txt`).
   - Cualquier otra unidad (`A:`..`Y:` salvo `C:` y `Z:`) → error `HostError::NotFound` (`STATUS_OBJECT_NAME_NOT_FOUND` / `INVALID_HANDLE_VALUE`).
4. Si comienza con `\` sin letra de unidad (`\Windows\system.ini`): relativo a la raíz de la unidad actual (`C:` si el `cwd` del proceso está bajo `/c`, o `Z:` si está fuera de `/c`).
5. Si es ruta relativa (`Temp\nota.txt` o `win32.txt`): se entrega sin `/` inicial al host para que `fs::resolve_path(&proc.cwd, rel)` la resuelva contra el directorio actual del proceso.

### 3.2. Traducción Ruta neutra VFS → DOS (`neutral_to_dos_path`)
- `/c` → `C:\`
- `/c/<subruta>` → `C:\<subruta con '\'>` (verificando frontera de componente: `/config` **no** pertenece a `/c`, se traduce como `Z:\config`).
- `/` → `Z:\`
- `/<subruta>` → `Z:\<subruta con '\'>`

### 3.3. Nuevas APIs Win32 en `kernel32.dll` (`subsystems/windows/`)
| Función Win32 | SSN interno | Offset stub (`ntdll` page) | Convención Win64 (`RCX, RDX`) y retorno (`RAX`) |
| :--- | :--- | :--- | :--- |
| `GetCurrentDirectoryA(nBufferLength, lpBuffer)` | `0x1036` | `0x5B0` | `RCX = nBufferLength (u32)`, `RDX = lpBuffer`. Si `nBufferLength > len`, copia `DOS_PATH\0` y retorna `len`. Si `nBufferLength <= len`, no escribe (o `lpBuffer` puede ser `NULL` si `nBufferLength == 0`) y retorna `len + 1`. En error retorna `0`. |
| `SetCurrentDirectoryA(lpPathName)` | `0x1037` | `0x5C0` | `RCX = lpPathName`. Traduce ruta DOS → VFS neutro, valida que exista como directorio y actualiza `proc.cwd`. Retorna `1` (`TRUE`) o `0` (`FALSE`). |

### 3.4. Búsqueda de DLLs PE32+
Al resolver imports externos (p. ej. `roket_ext.dll`), el cargador busca en orden:
1. `/c/Windows/System32/<dll>`
2. `/boot/<dll>`

## 4. Semántica de `DevFs` y `TmpFs`
- **`DevFs` (`/dev`)**:
  - `is_dir("/dev") == true`; `open_dir("/dev")` enumera `null`, `zero` y `fb0`.
  - `/dev/null`: `read` retorna `Ok(0)`; `write` retorna `Ok(buf.len())`.
  - `/dev/zero`: `read` escribe `0` en `buf` y retorna `Ok(buf.len())`; `write` retorna `Ok(buf.len())`.
  - `/dev/fb0`: devuelve `FramebufferObject` (unificando el acceso que antes estaba cableado como caso especial fuera de `kernel/src/fs/`).
  - Crear o borrar nodos bajo `/dev` retorna `Err(KernelError::PermissionDenied)`.
- **`TmpFs` (`/tmp`)**:
  - `is_dir("/tmp") == true`; soporta crear archivos, truncar, leer, escribir, `create_dir`, `open_dir` y `remove` en memoria RAM sin escribir sectores en `VirtIO-blk`.

## 5. Seguridad y casos borde
- Prohibido `.unwrap()` / `.expect()` / `panic!()` en rutas de syscall y VFS.
- `normalize_path` colapsa múltiples `/` consecutivos, `.` y `..`, impidiendo escapar por encima de `/` (`/../..` → `/`) o cruzar `/c/..` de forma inconsistente (`/c/..` → `/`, que en DOS corresponde a `Z:\`).
- En `GetCurrentDirectoryA`, si `nBufferLength > 0 && lpBuffer == 0` retorna `0` sin desreferenciar memoria; longitudes se validan antes de `copy_to_user`.
- Rutas vacías o con bytes NUL internos retornan error (`InvalidArgument` / `STATUS_INVALID_PARAMETER`).

## 6. Mapeo a `kernel/`
- `kernel/src/fs/mod.rs` implementa la tabla `MOUNTS`, `DevFs` (`NullDeviceObject`, `ZeroDeviceObject`, `FramebufferObject`), `TmpFs` jerárquico en memoria y el despacho a `fat32`.
- `open_node` en `kernel/src/fs/mod.rs` devuelve `Arc<dyn KernelObject>`, permitiendo abrir tanto archivos regulares como nodos de `/dev` con una única primitiva neutra.
- Todo proceso Windows recién creado (`spawn_user_binary_module`) inicia con `cwd = "/c"` si `/c` existe (o `"/"` en fallback), mientras que `fork` + `exec` conserva el `cwd` heredado del padre.

## 7. Plan de prueba
1. **Tests unitarios en host (`cargo test`)**:
   - `roket-windows`: pruebas unitarias de `translate_win_path` (`C:\`, `\??\C:\Windows\system.ini`, `Z:\boot\limine\limine.conf`, unidades inválidas `X:\`, frontera `/config` vs `/c/Temp`) y `neutral_to_dos_path`.
2. **Verificación en QEMU headless (`./scripts/run-qemu.sh --headless`)**:
   - `build-image.sh` estructura `/c/Windows/System32/roket_ext.dll`, `/c/Windows/system.ini`, `/c/Program Files`, `/c/Users/roket` y `/c/Temp`.
   - `c_app.elf`: verifica `/dev/null`, `/dev/zero`, escribe `/tmp/shared.txt` y `/c/Temp/hybrid.txt`, y lanza `hello_win.exe --hybrid` que lee ambos vía `\??\Z:\tmp\shared.txt` y `\??\C:\Temp\hybrid.txt`.
   - `win32_app.exe`: carga `roket_ext.dll` desde `/c/Windows/System32`, lee `C:\Windows\system.ini` y `Z:\boot\limine\limine.conf`, usa `SetCurrentDirectoryA("C:\\Temp")` + `GetCurrentDirectoryA`, y crea `WIN32.TXT` con ruta relativa.
   - `roket-sh.elf --test`: lista `/`, `/dev` y `/c`, entra con `cd /c/Temp` y verifica `cat WIN32.TXT` escrito desde Windows → `[BOOT] OK` (`exit=33`).
