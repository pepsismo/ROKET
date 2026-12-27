# Virtual `/proc`, Standard `std`/CRT Binaries (`msvcrt.dll`/UCRT), & Persistent Win32 Registry (`advapi32.dll`)

## 1. Verified Primary References (`../refs/` & Binary Disassembly)

### Linux (`x86_64`)
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `24   common  sched_yield         sys_sched_yield`
  - `28   common  madvise             sys_madvise`
  - `89   common  readlink            sys_readlink`
  - `102  common  getuid              sys_getuid`
  - `104  common  getgid              sys_getgid`
  - `107  common  geteuid             sys_geteuid`
  - `108  common  getegid             sys_getegid`
  - `144  common  sched_setscheduler  sys_sched_setscheduler`
  - `157  common  prctl               sys_prctl`
  - `204  common  sched_getaffinity   sys_sched_getaffinity`
  - `267  common  readlinkat          sys_readlinkat`
- Verified `rustc --target x86_64-unknown-linux-musl` (`std` multi-threaded binary disassembly):
  - `std::env::current_exe()` invokes `readlink("/proc/self/exe", buf, size)`.
  - `musl` `__pthread_create` invokes `mmap(PROT_NONE)` + `mprotect(RW)` + `clone(56)` (preserving child `%r9` function pointer) + `sched_setscheduler(144)` + `prctl(157)` + `munmap(11)` + `exit(60)`.
  - `std::thread::available_parallelism()` queries `sched_getaffinity(204)`.

### Windows (`x86_64` `advapi32.dll`, `kernel32.dll`, `msvcrt.dll` / UCRT API-Sets)
- `../refs/wine/include/winreg.h` (lines 106-205) & `../refs/wine/include/winnt.h`:
  - Root `HKEY` constants (both 32-bit and sign-extended 64-bit `ULONG_PTR` forms):
    - `HKEY_CLASSES_ROOT  = 0x8000_0000` (`0xFFFF_FFFF_8000_0000`) -> `HKCR`
    - `HKEY_CURRENT_USER  = 0x8000_0001` (`0xFFFF_FFFF_8000_0001`) -> `HKCU`
    - `HKEY_LOCAL_MACHINE = 0x8000_0002` (`0xFFFF_FFFF_8000_0002`) -> `HKLM`
    - `HKEY_USERS         = 0x8000_0003` (`0xFFFF_FFFF_8000_0003`) -> `HKU`
  - Value types: `REG_NONE = 0`, `REG_SZ = 1`, `REG_EXPAND_SZ = 2`, `REG_BINARY = 3`, `REG_DWORD = 4`, `REG_QWORD = 11`.
  - Dispositions: `REG_CREATED_NEW_KEY = 1`, `REG_OPENED_EXISTING_KEY = 2`.
  - `LSTATUS` codes (`winerror.h`): `ERROR_SUCCESS = 0`, `ERROR_FILE_NOT_FOUND = 2`, `ERROR_INVALID_HANDLE = 6`, `ERROR_INVALID_PARAMETER = 87`, `ERROR_MORE_DATA = 234`.
- Verified `x86_64-w64-mingw32-gcc -O2` default CRT (`__tmainCRTStartup`) disassembly:
  - Imports `api-ms-win-crt-{environment,heap,locale,math,private,runtime,stdio,string}-l1-1-0.dll` (Windows UCRT API-sets) — routed by the PE32+ loader to `/c/Windows/System32/msvcrt.dll`.
  - Imports 14 `KERNEL32.dll` startup helpers (`InitializeCriticalSection`, `EnterCriticalSection`, `LeaveCriticalSection`, `DeleteCriticalSection`, `TlsGetValue`, `SetUnhandledExceptionFilter`, `VirtualProtect`, `VirtualQuery`, `GetModuleHandleA`, `GetProcAddress`, `LoadLibraryA`, `FreeLibrary`, `GetLastError`, `Sleep`).
  - Unstripped MinGW PE32+ images contain up to 19 sections including `.debug_*` (`IMAGE_SCN_MEM_DISCARDABLE = 0x0200_0000`). `pe32plus.rs` raises `MAX_SECTIONS` to `32` and skips non-relocation discardable `.debug_*` sections at load time.

---

## 2. Part A — Virtual `/proc` (`ProcFs`) & Linux Standard Runtime

### Neutral Kernel Support (`kernel/src/task/mod.rs`, `kernel/src/mm/vma.rs`, `kernel/src/fs/mod.rs`)
1. **`Process.exe_path`**:
   - Stores normalized executable VFS path (e.g. `"/bin/std_app.elf"`, `"/c/Windows/System32/win_std_app.exe"`), populated on `spawn_user_binary_module`, inherited on `fork`, and updated on `execve`.
2. **Full Stack VMA Registration (`[0x7FFF_EFF8_0000 .. 0x7FFF_F000_4000)`)**:
   - The main user stack VMA spans the entire `528 KiB` stack region (top 16 KiB pre-mapped + lower 512 KiB demand-paged on `#PF`) so `/proc/self/maps` reports a single contiguous `rw-p ... [stack]` entry containing the active Ring 3 `RSP`.
3. **`MountBackend::ProcFs` mounted at `/proc`**:
   - `/proc` directory listing: `self`, `<current_pid>`, `cpuinfo`, `meminfo`, `version`, `mounts`.
   - `/proc/self` & `/proc/<pid>` directory listing: `exe`, `cwd`, `maps`, `status`, `cmdline`.
   - `fs::read_link(path)`:
     - `/proc/self/exe` or `/proc/<pid>/exe` -> target process's `exe_path`.
     - `/proc/self/cwd` or `/proc/<pid>/cwd` -> target process's `cwd`.
     - Existing non-symlink VFS file/dir -> `Err(KernelError::InvalidArgument)` (`-EINVAL`).
     - Non-existent path -> `Err(KernelError::NotFound)` (`-ENOENT`).
   - Generated `/proc` virtual files:
     - `/proc/meminfo`: `MemTotal`, `MemFree`, `MemAvailable` in `kB` from `mm::frame::stats()`.
     - `/proc/cpuinfo`: `processor`, `vendor_id`, `model name`, `cpu MHz`, `flags` (`fpu sse sse2 syscall nx`).
     - `/proc/version`: `Linux version 6.6.0-roket ...`.
     - `/proc/mounts`: mounted filesystems (`/`, `/dev`, `/proc`, `/tmp`, `/c`).
     - `/proc/self/status` (`/proc/<pid>/status`): `Name`, `State`, `Tgid`, `Pid`, `Threads`.
     - `/proc/self/maps` (`/proc/<pid>/maps`): formatted VMA lines from `AddressSpace::snapshot_vmas()`.

---

## 3. Part B — Persistent Virtual Windows Registry (`advapi32.dll`)

### Backing File & Format
- Stored persistently on FAT32 at `/c/Windows/System32/config/system.reg` (`C:\Windows\System32\config\system.reg`).
- Loaded lazily on first Registry call (seeded with default keys `HKLM\Software\Microsoft\Windows NT\CurrentVersion` -> `ProductName="roket Windows Personality"`, `CurrentBuild="26100"`, `SystemRoot="C:\\Windows"` if missing) and flushed back to `/c/Windows/System32/config/system.reg` on every `RegCreateKeyExA`, `RegSetValueExA`, and `RegDeleteValueA`.
- Line serialization format (deterministic, ASCII-safe, inspectable from `roket-sh` via `cat /c/Windows/System32/config/system.reg`):
  - `[KEY] HKLM\Software\Roket\Runtime`
  - `HKLM\Software\Roket\Runtime|Version|1|322e302d68796272696400` (`<full_key>|<val_name>|<dwType_dec>|<hex_bytes>`)
- Key paths and value names are matched **case-insensitively** (`\` normalized, leading/trailing `\` stripped), matching Windows NT Registry semantics.
- Open `HKEY` handles use tagged high-range values `0x4000_0000 + slot_idx` per process (or global spinlocked handle table keyed by `(pid, slot)`), while predefined root handles `0x8000_0000..=0x8000_0003` can be passed directly (with `lpSubKey`) or closed harmlessly (`RegCloseKey` -> `ERROR_SUCCESS`).

### `advapi32.dll` Stubs & SSNs (`0x7FFF_D000_0760..0x7BF`)
- `RegCreateKeyExA` (`0x760`, `SSN = 0x1050`)
- `RegOpenKeyExA` (`0x770`, `SSN = 0x1051`)
- `RegSetValueExA` (`0x780`, `SSN = 0x1052`)
- `RegQueryValueExA` (`0x790`, `SSN = 0x1053`)
- `RegDeleteValueA` (`0x7A0`, `SSN = 0x1054`)
- `RegCloseKey` (`0x7B0`, `SSN = 0x1055`)

---

## 4. Part C — `msvcrt.dll` / UCRT Forwarding & `kernel32.dll` CRT Helpers

### `kernel32.dll` Additions (`0x7FFF_D000_07C0..0x8FF`)
- **Ring 3 Fast-Path Stubs** (zero syscalls!):
  - `InitializeCriticalSection` / `DeleteCriticalSection`: zero/init `CRITICAL_SECTION` lock word (`mov qword ptr [rcx], 0; ret`).
  - `EnterCriticalSection`: atomic spin-acquire on `[rcx]` (`LockSemaphore`/`SpinCount` word) or re-entrant owner TID (`gs:[0x48]`) + recursion count!
  - `LeaveCriticalSection`: decrement recursion count / release owner TID!
  - `TlsAlloc` / `TlsGetValue` / `TlsSetValue` / `TlsFree`: per-thread 64-slot TLS array at `gs:[0x200 + slot * 8]` inside each thread's 4 KiB `TEB` page!
  - `SetUnhandledExceptionFilter`: returns `0` (`NULL` previous filter).
  - `FreeLibrary`: returns `1` (`TRUE`).
- **Syscall-Backed Stubs**:
  - `GetModuleHandleA(LPCSTR name)`: `NULL` -> returns `PEB.ImageBaseAddress` (`gs:[0x60] -> [peb+0x10]`); named system DLL -> returns `0x7FFF_D000_0000` (or loaded DLL base).
  - `LoadLibraryA(LPCSTR name)` / `GetProcAddress(HMODULE hMod, LPCSTR name)`: resolves built-in `kernel32`/`ntdll`/`advapi32`/`user32`/`gdi32`/`ws2_32` exports on `0x7FFF_D000_0000` or exports in loaded PE32+ DLLs (`0x3_0000_0000+`), returning `NULL` when absent (used by MinGW CRT feature probing!).
  - `VirtualProtect(lpAddress, dwSize, flNewProtect, lpflOldProtect)` (`SSN = 0x1056`): updates VMA protection via `AddressSpace::protect` and writes `PAGE_READWRITE` to `*lpflOldProtect`.
  - `VirtualQuery(lpAddress, lpBuffer, dwLength)` (`SSN = 0x1057`): populates 48-byte `MEMORY_BASIC_INFORMATION` (`#[repr(C)]`, verified size `48` on x64) from `AddressSpace` VMA lookup!

### `C:\Windows\System32\msvcrt.dll` (`userland/tests/windows/msvcrt.c`)
- Compiled as a genuine Ring 3 PE32+ DLL (`x86_64-w64-mingw32-gcc -shared -nostdlib ...`) exporting both traditional `msvcrt.dll` symbols (`malloc`, `calloc`, `realloc`, `free`, `printf`, `fprintf`, `sprintf`, `snprintf`, `vsnprintf`, `puts`, `fopen`, `fread`, `fwrite`, `fseek`, `ftell`, `fflush`, `fclose`, `memcpy`, `memmove`, `memset`, `memcmp`, `strlen`, `strcmp`, `strncmp`, `strcpy`, `strncpy`, `strchr`, `strstr`, `atoi`, `exit`, `_exit`, `abort`) AND Universal CRT (`api-ms-win-crt-*.dll`) entry points (`__stdio_common_vfprintf`, `__stdio_common_vsprintf`, `__acrt_iob_func`, `_initterm`, `_initterm_e`, `_configure_narrow_argv`, `_initialize_narrow_environment`, `__p___argc`, `__p___argv`, `__p__environ`, `__p__commode`, `__p__fmode`, `_crt_atexit`, `_cexit`, `_set_app_type`, `_set_new_mode`, `_configthreadlocale`, `__setusermatherr`, `_set_invalid_parameter_handler`, `__C_specific_handler`, `signal`).

---

## 5. QEMU Verification Plan
1. **Linux Standard Rust `std` Binary (`/bin/std_app.elf`)**:
   - Compiled with `rustc --target x86_64-unknown-linux-musl -C opt-level=2 userland/tests/linux/std_app.rs` (zero `#![no_std]`).
   - Verifies `std::env::current_exe()` == `"/bin/std_app.elf"`, reads `/proc/meminfo`, `/proc/cpuinfo`, `/proc/self/maps` (`[stack]`), and `/proc/self/status`, spawns 2 real `std::thread::spawn` threads computing a shared sum via `Arc<Mutex<u64>>`, writes `/c/Temp/rust_std_out.txt`, and prints `[TEST:linux-std] PASS (rust-std+procfs+readlink-exe+pthread+HashMap)`.
2. **Windows Standard MinGW C Binary (`/c/Windows/System32/win_std_app.exe`)**:
   - Compiled with `x86_64-w64-mingw32-gcc -O2 userland/tests/windows/win_std_app.c -ladvapi32 -o win_std_app.exe` (**NO `-nostdlib`**, real `int main(int argc, char **argv)`!).
   - Verifies `argc`/`argv`, `malloc`/`realloc`/`free`, `snprintf`/`printf`, `fopen`/`fwrite`/`fread`/`fclose` reading `/c/Temp/rust_std_out.txt` written by Rust `std` on Linux (!), and `advapi32.dll` `RegCreateKeyExA` + `RegSetValueExA` + `RegCloseKey` + `RegOpenKeyExA` + `RegQueryValueExA` (`HKLM\Software\Roket\Runtime`), printing `[TEST:win32-std-crt] PASS (mingw-crt-main+msvcrt+stdio+advapi32-reg)` and persisting `/c/Windows/System32/config/system.reg` on FAT32!
