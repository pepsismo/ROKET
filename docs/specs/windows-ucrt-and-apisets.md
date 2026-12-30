# Windows UCRT & API Set Redirection Specification (`docs/specs/windows-ucrt-and-apisets.md`)

Status: **Implemented / Verified** (Phase 3 of Windows personality roadmap).

## 1. API Set Canonicalization (`canonicalize_dll_name`)

Both PE32+ IAT resolution (`subsystems/windows/src/pe32plus.rs`) and runtime `LoadLibraryA/W` / `GetModuleHandleA/W` (`subsystems/windows/src/syscall.rs`) redirect Windows API Set contracts (case-insensitive prefix matching) through a single helper:

| Prefix / Contract | Redirect Target |
| --- | --- |
| `api-ms-win-core-*` | `kernel32.dll` (built-in) |
| `api-ms-win-security-*`, `api-ms-win-service-*` | `advapi32.dll` (built-in) |
| `api-ms-win-crt-*`, `ucrtbase.dll`, `vcruntime140.dll`, `msvcr120.dll` | `msvcrt.dll` (`/c/Windows/System32/msvcrt.dll`) |
| `ext-ms-win-ntuser-*` | `user32.dll` (built-in) |
| `ext-ms-win-gdi-*` | `gdi32.dll` (built-in) |

`/c/Windows/System32/ucrtbase.dll` is also installed in the boot images as a copy of `msvcrt.dll` for tools inspecting the filesystem directly.

## 2. New `msvcrt.dll` / `ucrtbase.dll` Exports

- **Memory / String / Ctype**: `memchr`, `strnlen`, `_stricmp`, `_strnicmp`, `strdup`, `_strdup`, `tolower`, `toupper`, `isdigit`, `isspace`, `isalpha`, `isalnum`, `isxdigit`
- **Conversion / Algorithms**: `strtol`, `strtoul`, `strtoll`, `strtoull`, `qsort` (iterative shell-sort, zero recursion), `bsearch`
- **Stdio / Files**: `fgetc`, `fgets`, `fputc`, `feof`, `ferror`, `clearerr`, `remove`, `rename`
- **CRT / Lifecycle / Environment**: `_errno`, `getenv`, `atexit`, `_crt_atexit`, `exit`, `_exit`, `abort`, `_initterm`, `_initterm_e`
- **Threading / Time**: `_beginthreadex`, `_endthreadex`, `_time64`, `time`, `clock`
