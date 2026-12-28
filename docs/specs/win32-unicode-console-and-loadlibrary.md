# Especificación: Win32 Unicode (`*W`), Consola Win32 y `LoadLibraryA/W` Dinámico en Tiempo de Ejecución

## 1. Objetivo
Dotar a la personalidad Windows (`PE32+` `x86_64`) de:
1. Conversión completa UTF-8 <-> UTF-16LE (`MultiByteToWideChar`, `WideCharToMultiByte`) incluyendo pares sustitutos (`U+10000..U+10FFFF`) y consultas de longitud (`0` / `-1`).
2. Familia Unicode `*W` de sistema de archivos, entorno, módulos y registro (`CreateFileW`, `DeleteFileW`, `CreateDirectoryW`, `RemoveDirectoryW`, `GetFileAttributesW`, `GetCurrentDirectoryW`, `SetCurrentDirectoryW`, `GetEnvironmentVariableW`, `GetModuleHandleW`, `LoadLibraryW`, `GetModuleFileNameA/W`, `RegCreateKeyExW`, `RegOpenKeyExW`, `RegSetValueExW`, `RegQueryValueExW`, `RegDeleteValueW`).
3. APIs nativas de consola Win32 (`GetConsoleMode`, `SetConsoleMode`, `WriteConsoleA/W`, `ReadConsoleA/W`, `GetConsoleScreenBufferInfo`).
4. Carga dinámica de bibliotecas `.dll` reales desde el VFS en tiempo de ejecución mediante `LoadLibraryA` / `LoadLibraryW` y resolución de símbolos por nombre y ordinal en `GetProcAddress`.

## 2. Fuentes y layouts verificados
Verificado mediante `_Static_assert` con `x86_64-w64-mingw32-gcc` (`<windows.h>`, `<wincon.h>`, `<winnls.h>`, `<winreg.h>`):
- `COORD`: `sizeof == 4` (`X: i16`, `Y: i16`).
- `SMALL_RECT`: `sizeof == 8` (`Left: i16`, `Top: i16`, `Right: i16`, `Bottom: i16`).
- `CONSOLE_SCREEN_BUFFER_INFO` (`#[repr(C)]`, `sizeof == 22`, alineación `2`):
  - `dwSize` (`COORD`, offset `0`)
  - `dwCursorPosition` (`COORD`, offset `4`)
  - `wAttributes` (`u16`, offset `8`, por defecto `0x0007`)
  - `srWindow` (`SMALL_RECT`, offset `10`)
  - `dwMaximumWindowSize` (`COORD`, offset `18`)
- Constantes NLS y consola:
  - `CP_ACP = 0`, `CP_UTF8 = 65001`, `ERROR_INSUFFICIENT_BUFFER = 122`, `ERROR_NO_UNICODE_TRANSLATION = 1113`.
  - Entrada consola: `ENABLE_PROCESSED_INPUT = 0x0001`, `ENABLE_LINE_INPUT = 0x0002`, `ENABLE_ECHO_INPUT = 0x0004`.
  - Salida consola: `ENABLE_PROCESSED_OUTPUT = 0x0001`, `ENABLE_WRAP_AT_EOL_OUTPUT = 0x0002`.

## 3. Mapa de stubs y SSNs (`ntdll_stub_vaddr + 0x910..0xAA0`)
| DLL | Símbolo | SSN | Offset stub |
| :--- | :--- | :--- | :--- |
| `kernel32.dll` | `MultiByteToWideChar` | `0x105C` | `0x910` |
| `kernel32.dll` | `WideCharToMultiByte` | `0x105D` | `0x920` |
| `kernel32.dll` | `CreateFileW` | `0x105E` | `0x930` |
| `kernel32.dll` | `DeleteFileW` | `0x105F` | `0x940` |
| `kernel32.dll` | `CreateDirectoryW` | `0x1060` | `0x950` |
| `kernel32.dll` | `RemoveDirectoryW` | `0x1061` | `0x960` |
| `kernel32.dll` | `GetFileAttributesW` | `0x1062` | `0x970` |
| `kernel32.dll` | `GetCurrentDirectoryW` | `0x1063` | `0x980` |
| `kernel32.dll` | `SetCurrentDirectoryW` | `0x1064` | `0x990` |
| `kernel32.dll` | `GetEnvironmentVariableW` | `0x1065` | `0x9A0` |
| `kernel32.dll` | `GetModuleHandleW` | `0x1066` | `0x9B0` |
| `kernel32.dll` | `LoadLibraryW` | `0x1067` | `0x9C0` |
| `kernel32.dll` | `GetModuleFileNameA` | `0x1068` | `0x9D0` |
| `kernel32.dll` | `GetModuleFileNameW` | `0x1069` | `0x9E0` |
| `kernel32.dll` | `GetConsoleMode` | `0x106A` | `0x9F0` |
| `kernel32.dll` | `SetConsoleMode` | `0x106B` | `0xA00` |
| `kernel32.dll` | `WriteConsoleA` | `0x106C` | `0xA10` |
| `kernel32.dll` | `WriteConsoleW` | `0x106D` | `0xA20` |
| `kernel32.dll` | `ReadConsoleA` | `0x106E` | `0xA30` |
| `kernel32.dll` | `ReadConsoleW` | `0x106F` | `0xA40` |
| `kernel32.dll` | `GetConsoleScreenBufferInfo` | `0x1070` | `0xA50` |
| `advapi32.dll` | `RegCreateKeyExW` | `0x1071` | `0xA60` |
| `advapi32.dll` | `RegOpenKeyExW` | `0x1072` | `0xA70` |
| `advapi32.dll` | `RegSetValueExW` | `0x1073` | `0xA80` |
| `advapi32.dll` | `RegQueryValueExW` | `0x1074` | `0xA90` |
| `advapi32.dll` | `RegDeleteValueW` | `0x1075` | `0xAA0` |

## 4. Carga dinámica `LoadLibraryA/W` y Registro Unicode
- Cada proceso PE32+ registra sus DLLs externas cargadas (tanto por IAT inicial como por `LoadLibraryA/W` en runtime) con `(nombre, ruta_vfs, base_vaddr, export_dir)` en bases `0x3_0000_0000 + slot * 0x1000_0000`.
- En runtime, `load_library` mapea las secciones del `.dll` en el `AddressSpace` y `PML4` activos respetando `W^X`, aplica `.reloc` (`IMAGE_REL_BASED_DIR64`) y resuelve su IAT transitivamente.
- `GetProcAddress(hModule, lpProcName)` soporta `HIWORD(lpProcName) == 0` (búsqueda por ordinal `1..0xFFFF`) y nombres C en `IMAGE_EXPORT_DIRECTORY` además de las DLLs integradas del sistema.
- `RegSetValueExW` / `RegQueryValueExW` convierten valores `REG_SZ` (`1`) y `REG_EXPAND_SZ` (`2`) entre UTF-16LE (`cbData` en bytes) y UTF-8 en la colmena persistente `/c/Windows/System32/config/system.reg`, permitiendo interoperabilidad transparente entre clientes `*A` y `*W`.
