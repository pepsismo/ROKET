# Especificación: Operaciones Completas de Directorios, `dup`, Entorno (`envp`/PEB) y Procesos en las 3 Personalidades (Linux + macOS + Windows)

## 1. Referencias verificadas (`../refs/`)
- **Linux (`../refs/linux`)**:
  - `arch/x86/entry/syscalls/syscall_64.tbl`: `dup` (`32`), `execve` (`59`, con `envp` en `RDX`), `mkdir` (`83`), `rmdir` (`84`), `unlink` (`87`).
  - `include/uapi/asm-generic/errno-base.h`, `errno.h`: `EXDEV = 18`, `ENOTDIR = 20`, `EISDIR = 21`, `ENOTEMPTY = 39`.
- **macOS / XNU (`../refs/xnu`)**:
  - `bsd/kern/syscalls.master`: `unlink` (`10`), `chdir` (`12`), `access` (`33`), `dup` (`41`), `dup2` (`90`), `rename` (`128`), `mkdir` (`136`), `rmdir` (`137`), `truncate` (`200`), `ftruncate` (`201`), `getdirentries64` (`344`).
  - `bsd/sys/dirent.h:102-135`: `struct direntry` 64-bit (`d_ino: u64` `+0`, `d_seekoff: u64` `+8`, `d_reclen: u16` `+16`, `d_namlen: u16` `+18`, `d_type: u8` `+20`, `d_name` `+21..`, alineado a 8 bytes; `DT_DIR = 4`, `DT_REG = 8`).
  - `bsd/sys/errno.h:110-190`: `EXDEV = 18`, `ENOTDIR = 20`, `EISDIR = 21`, `ENOTEMPTY = 66`.
- **Windows / Wine (`../refs/wine`)**:
  - `include/winternl.h:167-183`: `RTL_USER_PROCESS_PARAMETERS.CommandLine` (`+0x70`), `RTL_USER_PROCESS_PARAMETERS.Environment` (`PWSTR` en `+0x80`).
  - `include/minwinbase.h:71-83`: `WIN32_FIND_DATAA` (320 bytes; `dwFileAttributes` `+0`, `nFileSizeHigh` `+28`, `nFileSizeLow` `+32`, `cFileName[260]` `+44`, `cAlternateFileName[14]` `+304`).
  - `include/processthreadsapi.h:30-36`: `PROCESS_INFORMATION` (24 bytes en Win64: `hProcess: u64` `+0`, `hThread: u64` `+8`, `dwProcessId: u32` `+16`, `dwThreadId: u32` `+20`).
  - `include/winbase.h`: `FindFirstFileA`, `FindNextFileA`, `FindClose`, `GetFileAttributesA`, `RemoveDirectoryA`, `GetEnvironmentVariableA`, `CreateProcessA`, `WaitForSingleObject`.

## 2. Estructuras ABI y offsets verificados (`#[repr(C)]`)
- **macOS `DarwinDirent64Header`** (21 bytes cabecera + `d_name` NUL-terminated + padding a múltiplo de 8):
  - `d_ino`: `+0` (`u64`), `d_seekoff`: `+8` (`u64`), `d_reclen`: `+16` (`u16`), `d_namlen`: `+18` (`u16`), `d_type`: `+20` (`u8`), `d_name`: `+21`.
- **Windows `RtlUserProcessParameters64`**:
  - `command_line`: `+0x70` (`UnicodeString64`, 16 bytes), `environment`: `+0x80` (`u64`, puntero a bloque UTF-16LE `KEY=VAL\0...\0\0` en `peb_vaddr + 0x600`).
- **Windows `Win32FindDataA`** (320 bytes):
  - `dw_file_attributes`: `+0` (`u32`, `FILE_ATTRIBUTE_DIRECTORY = 0x10`, `FILE_ATTRIBUTE_ARCHIVE = 0x20`), `ft_creation_time..ft_last_write_time`: `+4..+28` (`[u32; 6]`), `n_file_size_high`: `+28` (`u32`), `n_file_size_low`: `+32` (`u32`), `dw_reserved0`: `+36`, `dw_reserved1`: `+40`, `c_file_name`: `+44` (`[u8; 260]`), `c_alternate_file_name`: `+304` (`[u8; 14]`), `_pad`: `+318` (`[u8; 2]`).
- **Windows `ProcessInformation64`** (24 bytes):
  - `h_process`: `+0` (`u64`), `h_thread`: `+8` (`u64`), `dw_process_id`: `+16` (`u32`), `dw_thread_id`: `+20` (`u32`).

## 3. Tablas de syscalls y servicios nuevos

### 3.1. Linux (`subsystems/linux/src/syscall.rs`)
| Nº (`RAX`) | Syscall | Parámetros | Comportamiento |
| :--- | :--- | :--- | :--- |
| `32` | `dup` | `(oldfd)` | Duplica `oldfd` en el menor FD libre (`ops.dup_handle`). |
| `59` | `execve` | `(path, argv, envp)` | Copia hasta 16 entradas de `envp` (`RDX`) y las propaga a la personalidad destino (Linux stack, macOS stack o Windows PEB `Environment`). |
| `83` | `mkdir` | `(path, mode)` | Crea directorio (`ops.create_dir`). |
| `84` | `rmdir` | `(path)` | Verifica que exista y sea directorio (`-ENOTDIR` si es archivo); elimina directorio vacío (`-ENOTEMPTY` si tiene hijos). |
| `87` | `unlink` | `(path)` | Verifica que no sea directorio (`-EISDIR` si es directorio); elimina archivo. |

### 3.2. macOS BSD (`subsystems/macos/src/syscall.rs`, clase `0x0200_0000 | nr`)
| Nº | Syscall | Parámetros | Comportamiento |
| :--- | :--- | :--- | :--- |
| `10` | `unlink` | `(path)` | Rechaza directorios con `EISDIR (21)` / `EPERM`; elimina archivo. |
| `12` | `chdir` | `(path)` | Cambia `proc.cwd` (`ops.set_cwd`). |
| `33` | `access` | `(path, amode)` | Verifica existencia en VFS (`0` o `ENOENT` + `CF=1`). |
| `41` / `90` | `dup` / `dup2` | `(oldfd)` / `(oldfd, newfd)` | Duplica descriptores en la tabla neutra de objetos. |
| `59` | `execve` | `(path, argv, envp)` | Propaga `argv` y `envp` (`RDX`) hacia cualquier personalidad destino. |
| `128` | `rename` | `(from, to)` | Renombrado atómico POSIX (`replace = true`, `EXDEV = 18` entre montajes). |
| `136` / `137` | `mkdir` / `rmdir` | `(path, mode)` / `(path)` | Crea o elimina directorio vacío (`ENOTEMPTY = 66`, `ENOTDIR = 20`). |
| `200` / `201` | `truncate` / `ftruncate` | `(path, len)` / `(fd, len)` | Redimensiona archivo por ruta o descriptor. |
| `344` | `getdirentries64` | `(fd, buf, bufsize, pos_ptr)` | Emite registros `direntry` de 64 bits alineados a 8 bytes y actualiza `*pos_ptr` si `!= 0`. |
- **Stack inicial Mach-O (`roket_macos::build_initial_stack`)**: construye el frame SysV/Darwin alineado a 16 bytes con `argc`, `argv[..]`, `NULL`, `envp[..]`, `NULL`, `apple[0]`, `NULL`.

### 3.3. Windows (`subsystems/windows/`, `kernel32.dll`)
| Función `kernel32.dll` | SSN | Stub | Semántica |
| :--- | :--- | :--- | :--- |
| `GetEnvironmentVariableA(name, buf, size)` | `0x103D` | `0x620` | Lee el bloque UTF-16LE `PEB->ProcessParameters->Environment` case-insensitively; retorna chars copiados (sin NUL), `len + 1` si `size <= len`, o `0` si no existe. |
| `GetFileAttributesA(path)` | `0x103E` | `0x630` | Retorna `0x10` (`DIRECTORY`), `0x20` (`ARCHIVE`) o `0xFFFFFFFF` (`INVALID_FILE_ATTRIBUTES`). |
| `RemoveDirectoryA(path)` | `0x103F` | `0x640` | Verifica que sea directorio y lo elimina si está vacío (`1` o `0`). |
| `FindFirstFileA(pattern, data_ptr)` | `0x1040` | `0x650` | Soporta `<dir>\*`, `<dir>\*.*` o ruta exacta `<dir>\<nombre>`; abre `DirObject` y llena `WIN32_FIND_DATAA` (320 bytes). Retorna handle o `INVALID_HANDLE_VALUE`. |
| `FindNextFileA(handle, data_ptr)` | `0x1041` | `0x660` | Avanza el `DirObject` llenando `WIN32_FIND_DATAA`; retorna `1` o `0`. |
| `FindClose(handle)` | `0x1042` | `0x670` | Cierra el handle de búsqueda; retorna `1` o `0`. |
| `WaitForSingleObject(handle, ms)` | `0x1043` | `0x680` | Espera terminación de un proceso hijo (`ProcessObject` o handle codificado de PID); retorna `WAIT_OBJECT_0 (0)` o `WAIT_FAILED (0xFFFFFFFF)`. |
| `CreateProcessA(app, cmdline, ..., proc_info)` | `0x1044` | `0x690` | Parsea `app` / `cmdline` (con soporte de comillas `"C:\Program Files\..."`), traduce ruta DOS → VFS, lanza proceso hijo de **cualquier personalidad** (`ELF64`, `PE32+` o `Mach-O`) heredando `cwd` y entorno, y llena `PROCESS_INFORMATION`. |

## 4. Seguridad y casos borde
- Prohibido `.unwrap()` / `.expect()` / `panic!()` en syscalls y constructores de stack/PEB.
- `CreateProcessA` lee los parámetros 5..10 desde el stack de usuario respetando el *shadow space* Win64 (`lpProcessInformation` es el 10º argumento → `[user_rsp + 0x50]`).
- `getdirentries64` verifica que cada registro alineado (`(21 + namlen + 1 + 7) & !7`) quepa dentro de `bufsize` antes de copiar a espacio de usuario.

## 5. Plan de prueba en QEMU headless
- **Linux (`c_app.elf`)**: prueba `dup(32)`, `mkdir(83)` / `unlink(87)` (`-EISDIR` sobre dir) / `rmdir(84)` (`-ENOTDIR` sobre archivo), y `execve` propagando variable de entorno personalizada `ROKET_CROSS_ENV=from-linux-59` hacia un hijo Windows `hello_win.exe --hybrid` que la lee con `PEB->ProcessParameters->Environment`!
- **macOS (`mac_app.macho`)**: verifica `argc`/`argv`/`envp` en su stack inicial, usa `mkdir(136)`, `chdir(12)`, `open+write`, `ftruncate(201)`, `rename(128)`, `getdirentries64(344)` listando `/c/Program Files/RoketDemo`, `dup(41)`/`dup2(90)` y `unlink(10)`/`rmdir(137)`.
- **Windows (`win32_app.exe`)**: lee `SYSTEMROOT` y `PROGRAMFILES` con `GetEnvironmentVariableA`, verifica `GetFileAttributesA` sobre directorio y archivo, enumera `C:\Program Files\RoketDemo\*` con `FindFirstFileA` + `FindNextFileA` + `FindClose`, e invoca `CreateProcessA` + `WaitForSingleObject` lanzando un proceso `/bin/hello.elf` (`Z:\bin\hello.elf`) desde Windows!
