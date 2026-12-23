# Especificación: Ampliación `kernel32.dll` (Heap, Tiempo, Archivos ANSI, `LastError`, Ordinales `ws2_32`)

## Referencias verificadas (`/home/pep/Projects/refs/wine`)
- `include/winternl.h`:
  - `PEB64.ProcessHeap` en offset `0x30` (`gs:[0x60]` -> `[peb + 0x30]`).
  - `TEB64.ClientId.UniqueProcess` en offset `0x40` (`gs:[0x40]`).
  - `TEB64.LastErrorValue` en offset `0x68` (`gs:[0x68]`).
- `include/winbase.h` / `include/winnt.h`:
  - `INVALID_HANDLE_VALUE = (HANDLE)(~0ULL)`
  - `CREATE_NEW = 1`, `CREATE_ALWAYS = 2`, `OPEN_EXISTING = 3`, `OPEN_ALWAYS = 4`, `TRUNCATE_EXISTING = 5`
  - `GENERIC_READ = 0x80000000`, `GENERIC_WRITE = 0x40000000`
  - `HEAP_ZERO_MEMORY = 0x00000008`

## Exports `kernel32.dll` agregados
1. **Fast-path Ring 3 (`TEB`/`PEB`, sin transición a Ring 0)**:
   - `GetLastError() -> DWORD`: lee `gs:[0x68]`.
   - `SetLastError(DWORD err)`: escribe `gs:[0x68]`.
   - `GetProcessHeap() -> HANDLE`: lee `PEB.ProcessHeap` (`0x0001_0000`).
   - `GetCurrentProcessId() -> DWORD`: lee `gs:[0x40]`.
2. **Servicios respaldados por primitivas neutras (`SSN 0x1030..0x1035`)**:
   - `HeapAlloc(hHeap, dwFlags, dwBytes) -> LPVOID` (`0x1030`): reserva+comitea región anónima RW con cabecera de 16 bytes (`magic`, `total_len`), retorna `base + 16` (16-byte aligned, cero-inicializado).
   - `HeapFree(hHeap, dwFlags, lpMem) -> BOOL` (`0x1031`): valida cabecera en `lpMem - 16` y libera la VMA con `free_memory`.
   - `Sleep(dwMilliseconds)` (`0x1032`): invoca `sleep_ns(ms * 1_000_000)`.
   - `GetTickCount64() -> ULONGLONG` (`0x1033`): retorna `monotonic_ns() / 1_000_000`.
   - `CreateFileA(lpFileName, dwDesiredAccess, dwShareMode, lpSec, dwCreationDisposition, dwFlags, hTemplate) -> HANDLE` (`0x1034`): normaliza rutas DOS (`C:\...` -> `/...`) y abre en VFS neutro.
   - `ReadFile(hFile, lpBuffer, nBytesToRead, lpBytesRead, lpOverlapped) -> BOOL` (`0x1035`): lee desde handle unificado.
3. **Importación por ordinal (`IMAGE_ORDINAL_FLAG64`)**:
   - `ws2_32.dll`: ordinales estándar Winsock (`2 -> bind`, `3 -> closesocket`, `17 -> recvfrom`, `20 -> sendto`, `23 -> socket`, `115 -> WSAStartup`, `116 -> WSACleanup`).
