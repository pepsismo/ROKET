# Especificación: Jerarquía Base Híbrida en Disco (`/bin`, `/lib`, `/etc`, `/usr/lib`, `/c/Windows/System32`) y Búsqueda de Librerías/Ejecutables

## 1. Referencias verificadas (`../refs/`)
- **Linux FHS / Dynamic Linker (`ld.so`)**:
  - `/home/pep/Projects/refs/linux/Documentation/admin-guide/binfmt-misc.rst` y convención SysV `x86_64` `PT_INTERP`: intérprete dinámico en `/lib/ld-roket.so`, búsqueda de `DT_NEEDED` en `/lib` y `/usr/lib`.
- **Windows (`SafeDllSearchMode` y `PATHEXT`)**:
  - `/home/pep/Projects/refs/wine/dlls/ntdll/loader.c`: orden de búsqueda de DLLs:
    1. Directorio desde el cual se cargó la aplicación (si `argv[0]` contiene ruta).
    2. Directorio del sistema `C:\Windows\System32` (`/c/Windows/System32`).
    3. Directorio de Windows `C:\Windows` (`/c/Windows`).
- **macOS (`dyld`)**:
  - `/home/pep/Projects/refs/xnu/EXTERNAL_HEADERS/mach-o/loader.h`: `LC_LOAD_DYLIB` en `/usr/lib/<name>.dylib` y fallback de `@rpath/<name>` / `@executable_path/<name>` hacia `/usr/lib` y `/lib`.

## 2. Jerarquía estándar de directorios en la imagen (`roket-uefi.img` y `roket.iso`)

| Ruta VFS | Rol / Contenido |
| :--- | :--- |
| `/boot` | **Exclusivamente** arranque: `/boot/roket-kernel` y `/boot/limine/limine.conf` |
| `/bin` | Ejecutables Unix (`roket-sh.elf`, `hello.elf`, `c_app.elf`, `fb_demo.elf`, `dyn_app.elf`, `net_opts.elf`, `hello_mac.macho`, `mac_app.macho`) |
| `/lib` | Enlazador dinámico ELF64 (`/lib/ld-roket.so`) y librerías compartidas `.so` (`/lib/libroket.so`) |
| `/usr/lib` | Librerías dinámicas Mach-O `.dylib` (`/usr/lib/libroket.dylib`) |
| `/etc` | Configuración base del sistema (`/etc/os-release`, `/etc/hostname`, `/etc/resolv.conf`, `/etc/passwd`) |
| `/home/roket` | Directorio inicial del usuario interactivo (`/home/roket/README.txt`) |
| `/dev`, `/tmp` | Puntos de montaje virtuales (`DevFs`, `TmpFs`) |
| `/c/Windows` | Configuración base Windows (`/c/Windows/system.ini`) |
| `/c/Windows/System32` | DLLs del sistema y ejecutables PE32+ (`roket_ext.dll`, `hello_win.exe`, `win32_app.exe`, `win_gfx.exe`, `win_net.exe`) |
| `/c/Program Files` | Aplicaciones instaladas en Windows |
| `/c/Users/roket` | Perfil de usuario en `C:\Users\roket` |
| `/c/Temp` | Directorio temporal persistente en `C:\Temp` |

## 3. Orden de búsqueda en cargadores dinámicos

### 3.1. Windows PE32+ `.dll` (`kernel/src/main.rs`)
Dado `dll_name` y `argv[0]` del ejecutable principal:
1. `<dir_de_argv0>/<dll_name>` (cuando `argv[0]` contiene `/`, p. ej. `/c/Program Files/RoketDemo/app.exe` → `/c/Program Files/RoketDemo/<dll_name>`).
2. `/c/Windows/System32/<dll_name>`.
3. `/c/Windows/<dll_name>`.
4. `/boot/<dll_name>` (fallback legacy).

### 3.2. Linux ELF64 `PT_INTERP` y `.so` (`userland/tests/linux/ld_roket.c`)
- `PT_INTERP`: `/lib/ld-roket.so`.
- Dado `DT_NEEDED` (`soname`):
  - Si comienza con `/`: se abre directamente.
  - Si es nombre relativo (`libroket.so`), se prueba en orden:
    1. `/lib/<soname>`
    2. `/usr/lib/<soname>`
    3. `/boot/<soname>` (fallback)
- `envp` inicial inyectado por `roket-linux`: `PATH=/bin:/c/Windows/System32`, `HOME=/home/roket`, `LD_LIBRARY_PATH=/lib:/usr/lib`.

### 3.3. macOS Mach-O `LC_LOAD_DYLIB` (`kernel/src/main.rs`)
Dado `dpath` de `LC_LOAD_DYLIB`:
1. Ruta exacta `dpath` (si empieza con `/`, p. ej. `/usr/lib/libroket.dylib`).
2. Si no existe o usa prefijo `@rpath/` / `@loader_path/` / `@executable_path/`, se extrae `<basename>` y se busca en:
   - `<dir_de_argv0>/<basename>`
   - `/usr/lib/<basename>`
   - `/lib/<basename>`

## 4. Resolución de `PATH` + extensiones híbridas en `roket-sh`
Cuando el usuario introduce un comando `cmd` sin `/` ni `\`:
1. Se recorren los directorios de búsqueda: `["/bin", "/c/Windows/System32", "/boot"]`.
2. En cada directorio `D` se prueba `access(candidate, F_OK == 0)` en orden:
   - `D/<cmd>` (coincidencia exacta, p. ej. `win32_app.exe`, `fb_demo.elf`)
   - Si `<cmd>` no tiene `.`: `D/<cmd>.elf`, `D/<cmd>.exe`, `D/<cmd>.macho` (estilo `PATHEXT` híbrido: escribir `win_gfx`, `dyn_app` o `mac_app` ejecuta el binario correspondiente sin exigir la extensión).
3. En modo interactivo (sin `--test`), `roket-sh` hace `chdir("/home/roket")` al iniciar si existe.

## 5. Seguridad y casos borde
- Todas las concatenaciones de rutas en `ld_roket.c` y `sh.c` comprueban límites estrictos del buffer (`sizeof(buf) - 1`) y terminan siempre en `'\0'`.
- En `kernel/src/main.rs`, la extracción de `<dir_de_argv0>` y `<basename>` usa `rfind('/')` sin indexaciones fuera de rango ni `.unwrap()`.

## 6. Plan de prueba en QEMU headless + `mdir`
- Arranque concurrente ejecutando `/bin/hello.elf`, `/bin/c_app.elf`, `/c/Windows/System32/hello_win.exe`, `/c/Windows/System32/win32_app.exe` y `/bin/hello_mac.macho`.
- `roket-sh` lanzado desde `/bin/roket-sh.elf`, verificando `cat /etc/os-release`, resolución de comandos sin extensión (`fb_demo`, `win_gfx`, `mac_app`, `dyn_app`), carga de `/lib/ld-roket.so` + `/lib/libroket.so`, `/usr/lib/libroket.dylib` y `/c/Windows/System32/roket_ext.dll` → `[BOOT] OK` (`exit=33`).
- Auditoría con `mdir -i build/roket-uefi.img ::/` y `::/boot` confirmando que `/boot` quedó limpio (solo `limine/` y `roket-kernel`) y la raíz contiene `EFI/`, `boot/`, `bin/`, `lib/`, `usr/`, `etc/`, `home/`, `c/`.
