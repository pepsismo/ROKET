# File-Backed `mmap`, `msync`, `mremap`, `pread`/`pwrite`, & Windows `SectionObject`

## 1. Verified Primary References (`../refs/`)

### Linux (`x86_64`)
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `9   common  mmap      sys_mmap` (`RDI=addr, RSI=len, RDX=prot, R10=flags, R8=fd, R9=off`)
  - `11  common  munmap    sys_munmap`
  - `17  common  pread64   sys_pread64` (`RDI=fd, RSI=buf, RDX=count, R10=pos`)
  - `18  common  pwrite64  sys_pwrite64` (`RDI=fd, RSI=buf, RDX=count, R10=pos`)
  - `25  common  mremap    sys_mremap` (`RDI=addr, RSI=old_len, RDX=new_len, R10=flags, R8=new_addr`)
  - `26  common  msync     sys_msync` (`RDI=start, RSI=len, RDX=flags`)
- `../refs/linux/include/uapi/asm-generic/mman-common.h` & `../refs/linux/include/uapi/linux/mman.h`:
  - `MAP_SHARED = 0x01`, `MAP_PRIVATE = 0x02`, `MAP_FIXED = 0x10`, `MAP_ANONYMOUS = 0x20`
  - `MS_ASYNC = 1`, `MS_INVALIDATE = 2`, `MS_SYNC = 4` (`MS_ASYNC | MS_SYNC` simultaneously is `-EINVAL`)
  - `MREMAP_MAYMOVE = 1`, `MREMAP_FIXED = 2`, `MREMAP_DONTUNMAP = 4` (`MREMAP_FIXED` without `MREMAP_MAYMOVE` is `-EINVAL`)

### macOS (`x86_64` XNU BSD Class `0x2000000`)
- `../refs/xnu/bsd/kern/syscalls.master`:
  - `65   msync(caddr_ut addr, size_ut len, int flags)`
  - `153  pread(int fd, user_addr_t buf, user_size_t nbyte, off_t offset)`
  - `154  pwrite(int fd, user_addr_t buf, user_size_t nbyte, off_t offset)`
  - `197  mmap(caddr_ut addr, size_ut len, int prot, int flags, int fd, off_t pos)`
- Darwin `sys/mman.h` flags:
  - `MAP_SHARED = 0x0001`, `MAP_PRIVATE = 0x0002`, `MAP_FIXED = 0x0010`, `MAP_ANON = 0x1000`
  - `MS_ASYNC = 0x0001`, `MS_INVALIDATE = 0x0002`, `MS_SYNC = 0x0010`

### Windows (`x86_64` `kernel32.dll` / `kernelbase.dll`)
- `../refs/wine/dlls/kernel32/sync.c` (line 430) & `../refs/wine/dlls/kernelbase/memory.c` (lines 124, 279, 289, 385):
  - `HANDLE WINAPI CreateFileMappingA(HANDLE hFile, SECURITY_ATTRIBUTES *sa, DWORD flProtect, DWORD dwMaximumSizeHigh, DWORD dwMaximumSizeLow, LPCSTR lpName)`
  - `LPVOID WINAPI MapViewOfFile(HANDLE hFileMappingObject, DWORD dwDesiredAccess, DWORD dwFileOffsetHigh, DWORD dwFileOffsetLow, SIZE_T dwNumberOfBytesToMap)`
  - `BOOL WINAPI FlushViewOfFile(LPCVOID lpBaseAddress, SIZE_T dwNumberOfBytesToFlush)`
  - `BOOL WINAPI UnmapViewOfFile(LPCVOID lpBaseAddress)`
- `../refs/wine/include/winnt.h` & `../refs/wine/include/winbase.h`:
  - `PAGE_READONLY = 0x02`, `PAGE_READWRITE = 0x04`, `PAGE_WRITECOPY = 0x08`
  - `SEC_IMAGE = 0x0100_0000`, `SEC_RESERVE = 0x0400_0000`, `SEC_COMMIT = 0x0800_0000`
  - `FILE_MAP_COPY = 0x01`, `FILE_MAP_WRITE = 0x02`, `FILE_MAP_READ = 0x04`, `FILE_MAP_ALL_ACCESS = 0x000F_001F`

---

## 2. Neutral `kernel/` Design

### A. Positional Non-Cursor I/O (`KernelObject::pread` / `KernelObject::pwrite`)
- `KernelObject` (`kernel/src/object/mod.rs`) gains:
  - `fn pread(&self, _offset: u64, _buf: &mut [u8]) -> Result<usize, KernelError> { Err(KernelError::NotSupported) }`
  - `fn pwrite(&self, _offset: u64, _buf: &[u8]) -> Result<usize, KernelError> { Err(KernelError::NotSupported) }`
  - `fn is_writable_file(&self) -> bool { false }`
- `FileObject` (`kernel/src/fs/mod.rs`):
  - `pread(offset, buf)` reads from `self.data` starting at `offset` **without reading or modifying `self.cursor`**. Returns `Ok(0)` when `offset >= data.len()`.
  - `pwrite(offset, buf)` verifies `self.writable`, writes into `self.data` at `offset` (zero-extending if `offset + buf.len() > data.len()`) **without modifying `self.cursor`**, and flushes to FAT32 when `self.persist_path` is `Some`.
  - Non-seekable objects (`PipeReadEnd`, `PipeWriteEnd`, `ConsoleObject`, `Socket`) inherit `Err(KernelError::NotSupported)`, which subsystems translate to `-ESPIPE` (`29`).

### B. `SectionObject` & Named Sections (`kernel/src/object/mod.rs` + `kernel/src/sync/wait.rs`)
- `SectionObject` (`ObjectKind::Section`):
  - Holds `backing: SectionStorage` (`File(Arc<dyn KernelObject>)` or `Pagefile(SpinLock<Vec<u8>>)` for `CreateFileMappingA(INVALID_HANDLE_VALUE, ...)`), `max_size: usize`, and `writable: bool`.
  - Implements `KernelObject` (`pread`, `pwrite`, `meta().size = max_size as u64`, `is_writable_file() = self.writable`).
  - Named sections (`lpName != NULL`) are registered in a `Weak<SectionObject>` registry (`open_or_create_named_section`), returning `(Arc<SectionObject>, already_existed)` so `CreateFileMappingA` sets `ERROR_ALREADY_EXISTS (183)` on a second open while sharing the exact same `SectionObject`!

### C. File-Backed & Shared VMAs, `msync`, `unmap_view`, & `mremap` (`kernel/src/mm/vma.rs`)
- `Vma` implements `Clone` (instead of `Copy`) so `VmaBacking` can hold RAII `Arc<dyn KernelObject>`:
  ```rust
  pub enum VmaBacking {
      Anonymous,
      DeviceMmio,
      FileShared {
          object: Arc<dyn KernelObject>,
          offset: u64,
          writeback_len: usize,
      },
  }
  ```
- **Lifetime & Writeback**:
  - `MAP_PRIVATE` / `FILE_MAP_COPY`: reserves + commits an `Anonymous` VMA and populates initial bytes via `object.pread(offset, ...)`. Subsequent user stores remain strictly private to the process and never modify `object`.
  - `MAP_SHARED` / `FILE_MAP_WRITE` / `FILE_MAP_READ`: reserves + commits a `VmaBacking::FileShared` VMA and populates initial bytes via `object.pread(offset, ...)`.
  - Holding `Arc<dyn KernelObject>` in `VmaBacking::FileShared` keeps the file/section alive even after the user calls `close(fd)` or `CloseHandle(hFile)` + `CloseHandle(hMap)`!
  - When `split_at(addr)` splits a `FileShared` VMA at delta `d = addr - start`, head keeps `(offset, writeback_len.min(d))` and tail gets `(offset + d, writeback_len.saturating_sub(d))`.
  - `AddressSpace::sync_range(start, len)` flushes any writable `FileShared` VMA pages intersecting `[start, start + len)` back via `object.pwrite(vma.offset + rel, ...)` (reading directly from the mapped physical frames via HHDM).
  - `AddressSpace::unmap(start, len)` and `AddressSpace::unmap_view(base)` (for Win32 `UnmapViewOfFile(lpBaseAddress)`, which takes only the base pointer!) automatically flush any writable `FileShared` subranges before unmapping and freeing their physical frames.
  - `AddressSpace::flush_all_shared()` is invoked on process termination (`exit_current_process` / final thread in `exit_current_user_thread`) so dirty `MAP_SHARED` / `MapViewOfFile` views are persisted even if the process exits without an explicit `munmap`!
- **`AddressSpace::remap(old_start, old_len, new_len, may_move, fixed_new_addr)` (`mremap(25)`)**:
  - Validates page alignment of `old_start` (and `fixed_new_addr` if `Some`) and contiguous VMA coverage of `[old_start, old_start + old_len)`.
  - `new_len == old_len` (without `fixed_new_addr`): no-op, returns `old_start`.
  - `new_len < old_len` (without `fixed_new_addr`): flushes & unmaps tail `[old_start + new_len, old_start + old_len)`, returns `old_start`.
  - `new_len > old_len` (in-place growth when `!fixed` and `[old_start + old_len, old_start + new_len)` is free): reserves + commits the extension with the existing VMA's permissions, returns `old_start`.
  - Relocating (`may_move == true`): reserves + commits a new VMA of `new_len` (at `fixed_new_addr` or `None`), copies `min(old_len, new_len)` bytes frame-to-frame via HHDM (preserving contents even on `PROT_READ`-only VMAs), unmaps `[old_start, old_start + old_len)`, and returns `new_start`. If `!may_move` and in-place growth is blocked, returns `Err(KernelError::OutOfMemory)` (`-ENOMEM`).

---

## 3. Syscall & Win32 ABI Contracts

### Linux (`subsystems/linux/src/syscall.rs`)
1. **`sys_mmap` (`RAX = 9`)**:
   - `RDI = addr`, `RSI = length`, `RDX = prot`, `R10 = flags`, `R8 = fd`, `R9 = offset`.
   - Requires `length > 0` and **exactly one** of `MAP_PRIVATE (0x02)` or `MAP_SHARED (0x01)` (`(flags & 0x03) == 0` or `== 0x03` -> `-EINVAL`).
   - Enforces W^X (`PROT_WRITE | PROT_EXEC` -> `-EACCES`).
   - If `MAP_ANONYMOUS (0x20)`: allocates zeroed memory (`MAP_PRIVATE` or `MAP_SHARED`).
   - If file-backed (`(flags & MAP_ANONYMOUS) == 0`):
     - Requires `(offset & 0xFFF) == 0` (`-EINVAL` if unaligned) and valid `fd >= 0` (`-EBADF` otherwise).
     - `MAP_SHARED` with `PROT_WRITE` requires the file descriptor to have `Rights::WRITE` and underlying file writability (`-EACCES` otherwise); `MAP_PRIVATE` with `PROT_WRITE` only requires `Rights::READ`!
2. **`sys_msync` (`RAX = 26`)**:
   - `RDI = addr`, `RSI = length`, `RDX = flags`.
   - Requires `(addr & 0xFFF) == 0`, `(flags & !(MS_ASYNC | MS_INVALIDATE | MS_SYNC)) == 0`, and `(flags & (MS_ASYNC | MS_SYNC)) != (MS_ASYNC | MS_SYNC)` (`-EINVAL` otherwise).
   - Calls `ops.sync_memory(addr, aligned_len)` (`-ENOMEM` if unmapped, per POSIX `msync`).
3. **`sys_mremap` (`RAX = 25`)**:
   - `RDI = old_addr`, `RSI = old_size`, `RDX = new_size`, `R10 = flags`, `R8 = new_addr`.
   - Rejects `(old_addr & 0xFFF) != 0`, `old_size == 0`, `new_size == 0`, unknown flags, or `MREMAP_FIXED` without `MREMAP_MAYMOVE` with `-EINVAL`.
4. **`sys_pread64` (`RAX = 17`) & `sys_pwrite64` (`RAX = 18`)**:
   - `RDI = fd`, `RSI = buf`, `RDX = count`, `R10 = pos` (`i64 < 0` -> `-EINVAL`).
   - Performs chunked positional I/O without mutating the open file description's seek offset; returns `-ESPIPE` on pipes/console/sockets.

### macOS (`subsystems/macos/src/syscall.rs`)
1. **`sys_mmap` (`197`)**: supports both `MAP_ANON (0x1000)` and file-backed `fd` (`args[4]`) + `offset` (`args[5]`) with `MAP_PRIVATE (0x02)` and `MAP_SHARED (0x01)`.
2. **`sys_msync` (`65`)**: flushes `MAP_SHARED` ranges.
3. **`sys_pread` (`153`) & `sys_pwrite` (`154`)**: positional non-cursor file I/O (`-ESPIPE` on pipes).

### Windows (`subsystems/windows/`)
- `kernel32!CreateFileMappingA` (`0x700`, `SSN = 0x104B`):
  - Supports both file-backed (`hFile != INVALID_HANDLE_VALUE`) and pagefile-backed (`hFile == INVALID_HANDLE_VALUE` with `size > 0`) sections, `PAGE_READONLY (0x02)` / `PAGE_READWRITE (0x04)` / `PAGE_WRITECOPY (0x08)`, and optional `lpName` (setting `LastError = ERROR_ALREADY_EXISTS (183)` on second open!).
- `kernel32!MapViewOfFile` (`0x710`, `SSN = 0x104C`):
  - Supports `FILE_MAP_READ (0x04)`, `FILE_MAP_WRITE (0x02)`, `FILE_MAP_ALL_ACCESS (0x000F_001F)`, and `FILE_MAP_COPY (0x01)`, page-aligned 64-bit `(dwFileOffsetHigh << 32) | dwFileOffsetLow`, and `dwNumberOfBytesToMap` (`0` -> map from offset to end of section!).
- `kernel32!FlushViewOfFile` (`0x740`, `SSN = 0x104D`): flushes dirty view bytes to backing section/file.
- `kernel32!UnmapViewOfFile` (`0x750`, `SSN = 0x104E`): flushes & unmaps the entire view starting at `lpBaseAddress`.

---

## 4. QEMU Verification Plan
- **Linux (`userland/tests/linux/c_app.c`)**:
  - `pread64(17)` / `pwrite64(18)` verifying file cursor (`lseek(fd, 0, SEEK_CUR)`) stays unmodified + `pread64` on pipe returns `-ESPIPE (-29)`.
  - File-backed `mmap` (`MAP_PRIVATE` write does NOT alter file on disk; `MAP_SHARED` write + `close(fd)` + `msync(MS_SYNC)` + `munmap` persists modified bytes to `/c/Temp/mmap_shared.bin` on FAT32!).
  - `mremap(25, MREMAP_MAYMOVE)` growing a `4 KiB` mapping to `32 KiB` and shrinking to `8 KiB` while preserving initial payload bytes.
- **macOS (`userland/tests/macos/mac_app.c`)**:
  - `pread(153)` / `pwrite(154)` preserving cursor + file-backed `mmap(197, MAP_SHARED)` reading and updating `/c/Temp/mmap_shared.bin` written by Linux!
- **Windows (`userland/tests/windows/win32_app.c`)**:
  - File-backed `CreateFileMappingA` + `CloseHandle(hFile)` + `MapViewOfFile(FILE_MAP_WRITE)` + `CloseHandle(hMap)` + `FlushViewOfFile` + `UnmapViewOfFile` persisting mutations to `C:\Temp\win_mmap.txt` AND `FILE_MAP_COPY` leaving disk file untouched, plus named pagefile-backed `CreateFileMappingA(INVALID_HANDLE_VALUE, ..., "RoketSharedSec")` sharing memory across two mapped views!
