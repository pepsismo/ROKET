# Especificación: Capa mínima `kernel32.dll` (`subsystems/windows`)

## 1. Referencias verificadas
- `../refs/wine/dlls/kernelbase/` y `../refs/wine/include/winbase.h`:
  - `STD_OUTPUT_HANDLE = (DWORD)-11` (`0xFFFF_FFF5`), `STD_ERROR_HANDLE = (DWORD)-12` (`0xFFFF_FFF4`)
  - `GetStdHandle(DWORD nStdHandle) -> HANDLE`
  - `GetCommandLineW(void) -> LPWSTR` (lee `PEB->ProcessParameters->CommandLine.Buffer` en `gs:[0x60] -> +0x20 -> +0x78`)
  - `WriteFile(HANDLE hFile, LPCVOID lpBuffer, DWORD nBytes, LPDWORD lpWritten, LPOVERLAPPED lpOverlapped) -> BOOL`
  - `CloseHandle(HANDLE hObject) -> BOOL`
  - `ExitProcess(UINT uExitCode) -> noreturn`

## 2. Arquitectura en `roket-windows`
- Se mapea una segunda página Ring 3 `RX` (`0x0000_7FFF_D000_1000`) con stubs Win64 nativos de `kernel32.dll` que invocan directamente las syscalls NT (`NtWriteFile`, `NtClose`, `NtTerminateProcess`) o leen `PEB` vía `gs:[0x60]`.
- `resolve_iat` resuelve importaciones de `ntdll.dll` y `kernel32.dll` indistintamente.

## 3. Plan de prueba en QEMU
- Compilar `userland/tests/windows/win32_app.c` enlazado contra `libkernel32.a` (importando `GetStdHandle`, `GetCommandLineW`, `WriteFile`, `ExitProcess`) y ejecutarlo desde disco FAT32 junto a los binarios Linux.
