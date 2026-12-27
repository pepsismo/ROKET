# Demand-Paged Stack Growth (`#PF`) & Multi-Threading (`clone` / `CreateThread`)

## 1. Verified Primary References (`../refs/`)

### Linux (`x86_64`)
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `56   common  clone              sys_clone`
  - `60   common  exit               sys_exit`
  - `186  common  gettid             sys_gettid`
  - `200  common  tkill              sys_tkill`
  - `218  common  set_tid_address    sys_set_tid_address`
  - `231  common  exit_group         sys_exit_group`
  - `234  common  tgkill             sys_tgkill`
- `../refs/linux/arch/x86/Kconfig` (lines 10-39) & `../refs/linux/kernel/fork.c` (lines 2943-2979):
  - `X86_32` selects `CLONE_BACKWARDS`; **`X86_64` does NOT select `CLONE_BACKWARDS`**.
  - Therefore `x86_64` uses the standard `#else` signature in `kernel/fork.c` line 2961:
    ```c
    SYSCALL_DEFINE5(clone,
        unsigned long, clone_flags,   // RDI
        unsigned long, newsp,         // RSI
        int __user *,  parent_tidptr, // RDX
        int __user *,  child_tidptr,  // R10
        unsigned long, tls)           // R8
    ```
- `../refs/linux/include/uapi/linux/sched.h` (lines 7-35):
  - `CSIGNAL              = 0x000000ff`
  - `CLONE_VM             = 0x00000100`
  - `CLONE_FS             = 0x00000200`
  - `CLONE_FILES          = 0x00000400`
  - `CLONE_SIGHAND        = 0x00000800`
  - `CLONE_VFORK          = 0x00004000`
  - `CLONE_THREAD         = 0x00010000`
  - `CLONE_SYSVSEM        = 0x00040000`
  - `CLONE_SETTLS         = 0x00080000`
  - `CLONE_PARENT_SETTID  = 0x00100000`
  - `CLONE_CHILD_CLEARTID = 0x00200000`
  - `CLONE_DETACHED       = 0x00400000` (legacy no-op flag accepted by Linux)
  - `CLONE_CHILD_SETTID   = 0x01000000`

### Windows (`x86_64` Win64 / NT)
- `../refs/wine/dlls/kernelbase/thread.c` (lines 169-213):
  - `CreateThread(SECURITY_ATTRIBUTES *sa, SIZE_T stack, LPTHREAD_START_ROUTINE start, LPVOID param, DWORD flags, LPDWORD id)`
  - `GetCurrentThreadId(void)` -> `HandleToULong(NtCurrentTeb()->ClientId.UniqueThread)` (`gs:[0x48]`)
  - `ExitThread(DWORD code)` -> terminates calling thread; terminates process if last thread.
- `../refs/wine/include/winternl.h` (lines 1182-1195):
  - `TEB.NtTib.StackBase` at `+0x08`, `StackLimit` at `+0x10`, `Self` at `+0x30`
  - `TEB.ClientId.UniqueProcess` at `+0x40` (`gs:[0x40]`)
  - `TEB.ClientId.UniqueThread` at `+0x48` (`gs:[0x48]`)
  - `TEB.ProcessEnvironmentBlock` at `+0x60` (`gs:[0x60]`)
  - `TEB.LastErrorValue` at `+0x68` (`gs:[0x68]`)

---

## 2. Part A — Recoverable Ring 3 `#PF` & Demand-Paged Stack Growth

### Architectural Requirements (`x86_64`)
1. **`swapgs` on Ring 3 CPU Exceptions (`kernel/src/arch/x86_64/idt.rs`)**:
   - `isr_common_stub` pushes 15 GPRs (`120` bytes) above `[vector, error_code, rip, cs, rflags, rsp, ss]`, placing `CS` at `[rsp + 144]` (identical to `irq_common_stub`).
   - On entry, if `([rsp + 144] & 3) != 0` (fault originated in `CPL3`), `isr_common_stub` **must** execute `swapgs` before calling `exception_dispatch`, and execute a matching `swapgs` before `iretq`. This ensures CPL0 exception handling runs with `GS_BASE = &PER_CPU` and preserves user `GS_BASE` (e.g. Windows `TEB`).
2. **IRQ-Safe Page Table & Frame Allocation Locks**:
   - `PAGING_LOCK` (`kernel/src/mm/paging.rs`) must use `lock_irqsave()` across all operations so page-table mutations cannot be interrupted by an ISR on the same CPU.
3. **Neutral `VmaState::DemandPaged` vs `VmaState::Reserved` (`kernel/src/mm/vma.rs`)**:
   - `VmaState::Reserved` remains strictly uncommitted (preserving Windows two-phase `MEM_RESERVE` + `MEM_COMMIT` semantics where touching a `MEM_RESERVE`-only page faults).
   - `VmaState::DemandPaged` marks virtual ranges backed by zeroed anonymous frames allocated lazily on first access (`#PF` or `uaccess::validate_user_range`).
   - Main user stack layout across all personalities (Linux, Windows, macOS):
     - Initial pre-mapped top: `[0x0000_7FFF_F000_0000 .. 0x0000_7FFF_F000_4000)` (`16 KiB`, 4 pages, `RW+NX+USER`), populated with initial `argv`/`envp`/`auxv`.
     - Demand-paged growth VMA: `[0x0000_7FFF_EFF8_0000 .. 0x0000_7FFF_F000_0000)` (`512 KiB`, 128 pages, `VmaState::DemandPaged`, `READ | WRITE | USER`, `VmaBacking::Anonymous`), providing a **`528 KiB` main user stack** with an unmapped guard region below `0x0000_7FFF_EFF8_0000`.
4. **Fault Resolution Rules**:
   - In `exception_dispatch` for vector `14` (`#PF`):
     - Attempt recovery **only** when `(frame.cs & 3) == 3` and `#PF` error code has:
       - `P == 0` (bit 0 = 0, non-present page),
       - `U == 1` (bit 2 = 1, user-mode access),
       - `R == 0` (bit 3 = 0, no reserved PTE bit violation),
       - `I == 0` (bit 4 = 0, data read/write, not instruction fetch on stack/anonymous data).
     - Call `mm::try_fault_in_user_page(VirtAddr(cr2 & !0xFFF), (error_code & (1 << 1)) != 0)`.
     - Under `process.address_space.lock_irqsave()`:
       - Verify `page_addr` lies inside a `Vma` with `VmaPerms::USER`, `VmaBacking::Anonymous`, `VmaState::DemandPaged`, and required read/write permissions.
       - If a sibling thread already mapped the page (`paging::is_user_accessible(page_addr, write)`), return `Ok(())`.
       - Otherwise split/isolate `[page_addr, page_addr + 4096)`, allocate a zeroed 4 KiB physical frame, map it in the active PML4 with `vma.perms.to_page_flags()`, mark the 4 KiB sub-VMA `VmaState::Committed`, and return `Ok(())` to `iretq`.
     - Any non-matching fault (`NULL` pointer, guard page below `0x7FFF_EFF8_0000`, write to read-only page `P=1`, NX instruction fetch `I=1`, or kernel `#PF`) falls through to the deterministic `[EXCEPTION]` diagnostic dump.
   - `uaccess::validate_user_range` also invokes `try_fault_in_user_page` when an unmapped page is encountered, so syscalls (`read`, `NtReadFile`, etc.) writing directly into untouched demand-paged stack buffers succeed seamlessly.

---

## 3. Part B — Syscall & Win32 Multi-Threading Contracts

### Linux `x86_64`

#### 1. `sys_clone` (`RAX = 56`)
- **Parameters**:
  - `RDI` = `clone_flags: u64`
  - `RSI` = `newsp: u64`
  - `RDX` = `parent_tidptr: u64` (`*mut i32`)
  - `R10` = `child_tidptr: u64` (`*mut i32`)
  - `R8`  = `tls: u64`
- **Supported Modes**:
  1. **Process Fork Mode** (`(clone_flags & CLONE_VM) == 0`):
     - Rejects `CLONE_THREAD` or `CLONE_SIGHAND` without `CLONE_VM` with `-EINVAL`.
     - Clones the process (`fork_process`, overriding child `RSP = newsp` if `newsp != 0`, `FS_BASE = tls` if `CLONE_SETTLS`), writes child PID/TID to `parent_tidptr` (`CLONE_PARENT_SETTID`) and child memory (`CLONE_CHILD_SETTID`), and sets child `clear_child_tid = child_tidptr` if `CLONE_CHILD_CLEARTID`.
  2. **Shared-Address-Space Thread Mode** (`(clone_flags & CLONE_VM) != 0`):
     - Requires `CLONE_THREAD | CLONE_SIGHAND` (standard `pthread_create` flags: `CLONE_VM | CLONE_FS | CLONE_FILES | CLONE_SIGHAND | CLONE_THREAD`, optionally combined with `CLONE_SYSVSEM | CLONE_SETTLS | CLONE_PARENT_SETTID | CLONE_CHILD_CLEARTID | CLONE_CHILD_SETTID | CLONE_DETACHED`); unsupported namespace/pidfd flags (`0x7E02_B000` mask) return `-EINVAL`.
     - Requires `newsp != 0` and canonical user `newsp <= USER_MAX_ADDR` (`-EINVAL` if `newsp == 0`).
     - If `CLONE_SETTLS`: validates canonical user `tls <= USER_MAX_ADDR` (`-EPERM` / `-EFAULT` -> `-EINVAL` / `-EFAULT`).
     - If `CLONE_PARENT_SETTID`: validates `parent_tidptr` is writable (`4` bytes) before spawning (`-EFAULT` on invalid pointer).
     - Spawns a new `Thread` sharing `Arc<Process>` (`pml4`, `address_space`, `objects`, `cwd`) with:
       - Cloned `TrapFrame` where `rax = 0` and `rsp = newsp`.
       - `user_fs_base = if CLONE_SETTLS { tls } else { parent_fs_base }`.
       - `clear_child_tid = if CLONE_CHILD_CLEARTID { child_tidptr } else { 0 }`.
     - Writes `(new_tid as i32)` to `parent_tidptr` (`CLONE_PARENT_SETTID`) and `child_tidptr` (`CLONE_CHILD_SETTID`, safe directly because parent and child share the active `CR3` / `AddressSpace`!).
     - Returns `new_tid as i64` in parent, `0` in child thread.

#### 2. `sys_set_tid_address` (`RAX = 218`)
- `RDI` = `tidptr: u64`
- Stores `tidptr` in the calling thread's `clear_child_tid` and returns `current_tid() as i64`.

#### 3. `sys_exit` (`RAX = 60`) vs `sys_exit_group` (`RAX = 231`)
- `sys_exit (60)`: calls `ops.exit_thread(status)`:
  - If the calling thread's `clear_child_tid != 0`, writes `0i32` to `clear_child_tid` via `copy_to_user` and wakes `1` waiter on `clear_child_tid` (`sync::wait::wake_user_addr(clear_child_tid, 4, 1)`).
  - Atomically decrements `process.live_threads`; **only** if `live_threads` reaches `0` does it mark `process.exited = true`, record `exit_code = status`, and close `process.objects`.
- `sys_exit_group (231)`: calls `ops.exit_process(status)` — terminates **all** threads in `process` immediately and closes `process.objects`.
- `sys_tgkill (234)`: `(tgid = RDI, tid = RSI, sig = RDX)` — validates `tgid` and `tid` (`-EINVAL` if `<= 0`, `-ESRCH` if not found).

---

### Windows (`x86_64` `kernel32.dll` / `ntdll.dll`)

#### 1. `GetCurrentThreadId` (`kernel32.dll` fast-path @ `0x7FFF_D000_0544`)
- Ring 3 stub: `mov eax, gs:[0x48]; ret` (`65 8B 04 25 48 00 00 00 C3`), reading `TEB.ClientId.UniqueThread` with zero kernel transitions.
- Main thread `TEB` (`0x7FFF_E000_1000`) has `ClientId.UniqueProcess` (`+0x40`) and `ClientId.UniqueThread` (`+0x48`) initialized to the real kernel `(pid, main_tid)` prior to first execution.

#### 2. `CreateThread` (`kernel32.dll` @ `0x7FFF_D000_06E0`, `SSN = 0x1049`)
- **Win64 Signature**:
  - `R10` (`RCX`) = `lpThreadAttributes` (optional, ignored)
  - `RDX` = `dwStackSize` (`0` -> default `64 KiB`; rounded up to 4 KiB pages, capped to `[16 KiB .. 1 MiB]`)
  - `R8`  = `lpStartAddress` (non-null canonical user code pointer; `0` -> `ERROR_INVALID_PARAMETER`, returns `NULL`)
  - `R9`  = `lpParameter` (`u64`)
  - `[user_rsp + 0x28]` = `dwCreationFlags` (`0` or `STACK_SIZE_PARAM_IS_A_RESERVATION = 0x0001_0000`; `CREATE_SUSPENDED = 0x4` unsupported -> sets `LastError = ERROR_NOT_SUPPORTED (50)`, returns `NULL`)
  - `[user_rsp + 0x30]` = `lpThreadId` (optional `*mut u32`)
- **Execution**:
  1. Allocates a per-thread user stack VMA (`stack_len`, `READ | WRITE | USER`) + a dedicated 4 KiB `TEB` page (`READ | WRITE | USER`) in the shared `AddressSpace`.
  2. Initializes the new thread's `TEB64`:
     - `tib.stack_base = stack_top`, `tib.stack_limit = stack_base`, `tib.self_ptr = new_teb_vaddr`
     - `client_id = { unique_process: current_pid, unique_thread: new_tid }`
     - `peb = 0x0000_7FFF_E000_0000` (shared process `PEB64`)
  3. Launches the thread at the Ring 3 `RtlUserThreadStart` trampoline (`0x0000_7FFF_D000_0720`) with `RSP = stack_top` (`16`-byte aligned), `R12 = lpStartAddress`, `R13 = lpParameter`, and `user_gs_base = new_teb_vaddr`.
     - Trampoline reserves **32-byte Win64 shadow space** (`sub rsp, 0x20`), moves `rcx = r13`, executes `call r12`, and passes `eax` directly to `ExitThread` (`SSN = 0x104A`).
  4. Wraps `ThreadObject { tid: new_tid }` in `process.objects` with `READ | WAIT | DUP | CLOSE`, writes `new_tid as u32` to `*lpThreadId` if non-null, and returns Win32 `HANDLE = (kh << 2)`.

#### 3. `ExitThread` (`kernel32.dll` @ `0x7FFF_D000_06F0`, `SSN = 0x104A`)
- `R10` (`RCX`) = `dwExitCode: u32`.
- Calls `ops.exit_thread(dwExitCode as i32)`: marks the `Thread` exited (signaling any `WaitForSingleObject(hThread, ...)` waiters!) and terminates the process only if no live threads remain.

---

## 4. Neutral `kernel/` Mapping
- `kernel/src/arch/x86_64/idt.rs`: conditional Ring 3 `swapgs` in `isr_common_stub` + recoverable Ring 3 `#PF` hook.
- `kernel/src/mm/vma.rs` & `uaccess.rs`: `VmaState::DemandPaged`, `AddressSpace::reserve_demand_paged`, `AddressSpace::fault_in_page`, `mm::try_fault_in_user_page`.
- `kernel/src/task/mod.rs`: `Process.live_threads`, `Thread.clear_child_tid`, `Thread.exit_code`, `spawn_user_thread_with_frame`, `exit_current_user_thread`, `wait_for_thread_exit`, `set_current_clear_child_tid`.
- `kernel/src/object/mod.rs`: `ThreadObject { pub tid: u64 }` (`ObjectKind::Thread`).

## 5. QEMU Verification Plan
- **Linux (`userland/tests/linux/c_app.c`)**:
  1. Touch a **96 KiB stack buffer** across 24 pages (faulting in ~20 pages via Ring 3 `#PF`) + `read()` directly into an untouched stack page via `uaccess` demand-faulting.
  2. Spawn 2 concurrent worker threads via `clone(CLONE_VM | CLONE_FS | CLONE_FILES | CLONE_SIGHAND | CLONE_THREAD | CLONE_SETTLS | CLONE_PARENT_SETTID | CLONE_CHILD_CLEARTID)`, each verifying its own `FS_BASE` TLS value and `gettid() != getpid()`, atomically incrementing a shared counter (`__atomic_fetch_add`) across yields, exiting via `SYS_EXIT (60)` (without killing the process!), and joined by main thread via `futex(&tid, FUTEX_WAIT, ...)`.
- **Windows (`userland/tests/windows/win32_app.c`)**:
  1. Touch a **64 KiB stack array** using `__chkstk` / volatile strided writes across 16 stack pages (verifying `#PF` demand stack growth while preserving Windows `GS_BASE` / `TEB` across `swapgs`!).
  2. Spawn a worker thread via `CreateThread`, verify `GetCurrentThreadId()` inside the worker matches `dwThreadId` and differs from main thread's `GetCurrentThreadId()` while `GetCurrentProcessId()` matches, synchronize via shared memory + `WaitForSingleObject(hThread, INFINITE)` + `CloseHandle(hThread)`.
