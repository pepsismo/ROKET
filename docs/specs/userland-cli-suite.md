# Especificación: Suite de Utilidades CLI POSIX (`/bin`) y Win32 (`C:\Windows\System32`)

## 1. Objetivo
Incorporar una suite real y ligera de utilidades CLI nativas para **Linux ELF64** (`/bin`) y **Windows PE32+** (`/c/Windows/System32`) que operen de forma transparente sobre el VFS unificado (`/`, `/c`, `/etc`, `/home/roket`) y los pipes multi-ABI de `roket-sh`.

## 2. Utilidades POSIX (`/bin`)
| Binario | Origen | Formato | Uso y contrato |
| :--- | :--- | :--- | :--- |
| `/bin/grep.elf` | `userland/utils/posix/grep.c` | ELF64 PIE (`-nostdlib`, ~10 KiB) | `grep [-v] [-i] [-c] <pattern> [file]` — filtra líneas desde `stdin` o archivo; `exit=0` si hay coincidencia, `exit=1` si no. |
| `/bin/wc.elf` | `userland/utils/posix/wc.c` | ELF64 PIE (`-nostdlib`, ~10 KiB) | `wc [-l\|-w\|-c] [file]` — cuenta líneas, palabras y bytes desde `stdin` o archivo. |
| `/bin/head.elf` | `userland/utils/posix/head.c` | ELF64 PIE (`-nostdlib`, ~10 KiB) | `head [-n N] [file]` — emite las primeras `N` líneas (por defecto `10`). |
| `/bin/hexdump.elf` | `userland/utils/posix/hexdump.c` | ELF64 PIE (`-nostdlib`, ~10 KiB) | `hexdump [-n N] [file]` — volcado hexadecimal + ASCII de 16 bytes por línea. |
| `/bin/roket-box.elf` | `userland/utils/roket_box.rs` | ELF64 PIE Rust `std` (`x86_64-unknown-linux-musl`) | Multi-call: `roket-box <grep\|wc\|head\|tail\|hexdump\|find> [args...]`. |

## 3. Utilidades Win32 (`C:\Windows\System32`)
Compiladas con `x86_64-w64-mingw32-gcc -O2 -s -Wl,--dynamicbase` sobre el CRT estándar (`msvcrt.dll`), `kernel32.dll` y `advapi32.dll`:

| Binario | Origen | Uso y contrato |
| :--- | :--- | :--- |
| `C:\Windows\System32\sysinfo.exe` | `userland/utils/win32/sysinfo.c` | Muestra PID (`GetCurrentProcessId`), uptime (`GetTickCount64`), directorio actual (`GetCurrentDirectoryW`), `SystemRoot` (`GetEnvironmentVariableW`), ruta del módulo (`GetModuleFileNameW`), geometría de consola (`GetConsoleScreenBufferInfo`) y `ProductName` del registro (`RegOpenKeyExW` + `RegQueryValueExW`). |
| `C:\Windows\System32\reg.exe` | `userland/utils/win32/reg.c` | `reg query <KEY> /v <VAL>` y `reg add <KEY> /v <VAL> /t REG_SZ\|REG_DWORD /d <DATA>` sobre la colmena persistente `C:\Windows\System32\config\system.reg`. |
| `C:\Windows\System32\findstr.exe` | `userland/utils/win32/findstr.c` | `findstr <pattern> [file]` — filtra líneas desde `stdin` o archivo; permite pipelines híbridos Linux <-> Windows. |

## 4. Pruebas de integración en `roket-sh --test`
- `cat /etc/os-release | grep roket`
- `wc /etc/os-release`
- `head -n 2 /etc/os-release`
- `hexdump -n 16 /etc/hostname`
- `roket-box find /c/Windows`
- `sysinfo | findstr ProductName`
- `reg add HKLM\Software\Roket\Cli /v Status /t REG_SZ /d phase6-ok`
- `reg query HKLM\Software\Roket\Cli /v Status | grep phase6-ok`
