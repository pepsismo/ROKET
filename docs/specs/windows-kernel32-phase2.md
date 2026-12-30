# Windows `kernel32.dll` Phase 2 Specification (`docs/specs/windows-kernel32-phase2.md`)

Status: **Implemented / Verified** (Phase 2 of Windows personality roadmap).

## 1. New `kernel32.dll` Exports, SSNs & Stub Offsets

| Export | SSN | Stub Offset |
| --- | --- | --- |
| `InitializeSRWLock` | `0x109E` | `0xCC0` |
| `AcquireSRWLockExclusive` | `0x109F` | `0xCD0` |
| `ReleaseSRWLockExclusive` | `0x10A0` | `0xCE0` |
| `AcquireSRWLockShared` | `0x10A1` | `0xCF0` |
| `ReleaseSRWLockShared` | `0x10A2` | `0xD00` |
| `TryAcquireSRWLockExclusive` | `0x10A3` | `0xD10` |
| `InitializeConditionVariable` | `0x10A4` | `0xD20` |
| `SleepConditionVariableSRW` | `0x10A5` | `0xD30` |
| `WakeConditionVariable` | `0x10A6` | `0xD40` |
| `WakeAllConditionVariable` | `0x10A7` | `0xD50` |
| `WaitForMultipleObjects` | `0x10A8` | `0xD60` |
| `TerminateProcess` | `0x10A9` | `0xD70` |
| `CreateProcessW` | `0x10AA` | `0xD80` |
| `GetCommandLineA` | `0x10AB` | `0xD90` |
| `SetFilePointerEx` | `0x10AC` | `0xDA0` |
| `GetFileSizeEx` | `0x10AD` | `0xDB0` |
| `GetFullPathNameA` | `0x10AE` | `0xDC0` |
| `GetFullPathNameW` | `0x10AF` | `0xDD0` |
| `GetFileAttributesExA` | `0x10B0` | `0xDE0` |
| `GetFileAttributesExW` | `0x10B1` | `0xDF0` |
| `FindFirstFileW` | `0x10B2` | `0xE00` |
| `FindNextFileW` | `0x10B3` | `0xE10` |
| `MoveFileExA` | `0x10B4` | `0xE20` |
| `MoveFileExW` | `0x10B5` | `0xE30` |
| `QueryPerformanceCounter` | `0x10B6` | `0xE40` |
| `QueryPerformanceFrequency` | `0x10B7` | `0xE50` |
| `GetSystemInfo` | `0x10B8` | `0xE60` |
| `DuplicateHandle` | `0x10B9` | `0xE70` |
| `HeapReAlloc` | `0x10BA` | `0xE80` |

## 2. Verified ABI Struct Layouts (x86_64)

- **`WIN32_FILE_ATTRIBUTE_DATA`**: 36 bytes (`dwFileAttributes @ 0`, `nFileSizeHigh @ 28`, `nFileSizeLow @ 32`)
- **`WIN32_FIND_DATAW`**: 592 bytes (`dwFileAttributes @ 0`, `nFileSizeHigh @ 28`, `nFileSizeLow @ 32`, `cFileName[260] @ 44`)
- **`SYSTEM_INFO`**: 48 bytes (`wProcessorArchitecture @ 0 = 9`, `dwPageSize @ 4 = 4096`, `lpMinimumApplicationAddress @ 8 = 0x10000`, `lpMaximumApplicationAddress @ 16 = 0x7FFF_FFFE_FFFF`, `dwActiveProcessorMask @ 24 = 0xF`, `dwNumberOfProcessors @ 32 = 4`, `dwProcessorType @ 36 = 8664`, `dwAllocationGranularity @ 40 = 65536`)

## 3. Synchronization Semantics

- **`SRWLOCK`**: tracked per `(pid, lock_ptr)` in a fixed spinlock-guarded table (`MAX_SRW_SLOTS = 32`). State `0` = unlocked, `1` = exclusive owner, `count << 1` (`>= 2`) = shared readers.
- **`CONDITION_VARIABLE`**: tracked per `(pid, cv_ptr)` (`MAX_CV_SLOTS = 32`) with monotonic `gen: u64` and `wake_budget: u32`. `SleepConditionVariableSRW` releases the associated `SRWLOCK`, waits until `gen` advances with available wake budget (or deadline expires -> `ERROR_TIMEOUT = 1460`), and re-acquires the `SRWLOCK` before returning.
