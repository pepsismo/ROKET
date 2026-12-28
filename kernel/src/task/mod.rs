use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU64, AtomicUsize, Ordering};

use crate::arch::x86_64::context::{self, CpuContext, FxSaveArea, ThreadArchState, TrapFrame};
use crate::arch::x86_64::{gdt, halt_loop, syscall};
use crate::error::KernelError;
use crate::mm::vma::AddressSpace;
use crate::mm::{PhysAddr, paging};
use crate::object::{ConsoleObject, HandleId, ObjectTable, Rights};
use crate::sync::spinlock::SpinLock;

const KERNEL_STACK_SIZE: usize = 64 * 1024; // 64 KiB per thread (safe for unoptimized debug builds)
const DEFAULT_MAX_HANDLES: usize = 256;

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProcessId(pub u64);

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ThreadId(pub u64);

/// Opaque ABI personality identifier stored per process.
/// `0` is reserved for native kernel threads; external subsystems register
/// their own non-zero IDs without leaking OS-specific enums into `kernel/`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersonalityId(pub u8);

impl PersonalityId {
    pub const NATIVE_KERNEL: Self = Self(0);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ThreadState {
    Ready,
    Running,
    Blocked,
    Exited,
}

/// Neutral process container shared across all ABI personalities.
pub struct Process {
    pub pid: ProcessId,
    pub personality: AtomicU8,
    pub pml4_phys: AtomicU64,
    pub address_space: SpinLock<AddressSpace>,
    pub objects: SpinLock<ObjectTable>,
    pub cwd: SpinLock<String>,
    pub exe_path: SpinLock<String>,
    pub sig_mask: AtomicU64,
    pub sig_pending: AtomicU64,
    /// Opaque `(handler, flags, restorer, mask)` slots indexed by `1..=64`.
    pub sig_actions: SpinLock<[(u64, u64, u64, u64); 65]>,
    /// Opaque `(ss_sp, ss_flags, ss_size)` alternate signal stack (`2` = `SS_DISABLE`).
    pub alt_stack: SpinLock<(u64, i32, u64)>,
    pub brk_start: AtomicU64,
    pub brk_current: AtomicU64,
    pub live_threads: AtomicUsize,
    pub exit_code: AtomicI64,
    /// `0` on normal exit, or `1..=64` when terminated by an unhandled fault/signal.
    pub term_signal: AtomicU8,
    pub exited: AtomicBool,
    pub reaped: AtomicBool,
}

impl Process {
    pub fn pml4(&self) -> PhysAddr {
        PhysAddr(self.pml4_phys.load(Ordering::Acquire))
    }

    pub fn personality_id(&self) -> PersonalityId {
        PersonalityId(self.personality.load(Ordering::Acquire))
    }

    pub fn new_kernel_process(pid: ProcessId) -> Self {
        let mut objects = ObjectTable::new(DEFAULT_MAX_HANDLES);
        let console: Arc<dyn crate::object::KernelObject> = Arc::new(ConsoleObject);
        let _ = objects.insert_at(
            HandleId(1),
            Arc::clone(&console),
            Rights::WRITE | Rights::DUP | Rights::CLOSE,
        );
        let _ = objects.insert_at(
            HandleId(2),
            console,
            Rights::WRITE | Rights::DUP | Rights::CLOSE,
        );

        let pml4_phys = paging::active_pml4();
        Self {
            pid,
            personality: AtomicU8::new(PersonalityId::NATIVE_KERNEL.0),
            pml4_phys: AtomicU64::new(pml4_phys.as_u64()),
            address_space: SpinLock::new(AddressSpace::from_pml4(pml4_phys)),
            objects: SpinLock::new(objects),
            cwd: SpinLock::new(String::from("/")),
            exe_path: SpinLock::new(String::new()),
            sig_mask: AtomicU64::new(0),
            sig_pending: AtomicU64::new(0),
            sig_actions: SpinLock::new([(0, 0, 0, 0); 65]),
            alt_stack: SpinLock::new((0, 2, 0)),
            brk_start: AtomicU64::new(0),
            brk_current: AtomicU64::new(0),
            live_threads: AtomicUsize::new(1),
            exit_code: AtomicI64::new(0),
            term_signal: AtomicU8::new(0),
            exited: AtomicBool::new(false),
            reaped: AtomicBool::new(false),
        }
    }

    pub fn new_user_process(
        pid: ProcessId,
        personality: PersonalityId,
        pml4_phys: PhysAddr,
        brk_start: u64,
        objects: ObjectTable,
    ) -> Self {
        Self {
            pid,
            personality: AtomicU8::new(personality.0),
            pml4_phys: AtomicU64::new(pml4_phys.as_u64()),
            address_space: SpinLock::new(AddressSpace::from_pml4(pml4_phys)),
            objects: SpinLock::new(objects),
            cwd: SpinLock::new(String::from("/")),
            exe_path: SpinLock::new(String::new()),
            sig_mask: AtomicU64::new(0),
            sig_pending: AtomicU64::new(0),
            sig_actions: SpinLock::new([(0, 0, 0, 0); 65]),
            alt_stack: SpinLock::new((0, 2, 0)),
            brk_start: AtomicU64::new(brk_start),
            brk_current: AtomicU64::new(brk_start),
            live_threads: AtomicUsize::new(1),
            exit_code: AtomicI64::new(0),
            term_signal: AtomicU8::new(0),
            exited: AtomicBool::new(false),
            reaped: AtomicBool::new(false),
        }
    }
}

/// Neutral schedulable execution thread.
pub struct Thread {
    pub tid: ThreadId,
    #[allow(dead_code)]
    pub pid: ProcessId,
    pub process: Arc<Process>,
    pub state: ThreadState,
    pub arch: ThreadArchState,
    pub clear_child_tid: u64,
    pub exit_code: i32,
    user_entry_ip: u64,
    user_initial_rsp: u64,
    fork_frame: Option<TrapFrame>,
    _kernel_stack: Vec<u8>,
}

unsafe extern "C" {
    fn kernel_thread_trampoline();
    fn user_thread_trampoline();
    fn fork_child_trampoline();
}

global_asm!(
    r#"
.global kernel_thread_trampoline
kernel_thread_trampoline:
    // `r12` holds the Rust entry function pointer (`fn()`).
    mov rdi, r12
    call kernel_thread_rust_entry

.global user_thread_trampoline
user_thread_trampoline:
    call user_thread_rust_entry

.global fork_child_trampoline
fork_child_trampoline:
    call fork_child_rust_entry
"#
);

#[unsafe(no_mangle)]
extern "C" fn kernel_thread_rust_entry(entry_addr: u64) -> ! {
    // SAFETY: `entry_addr` was constructed from a valid `fn()` pointer in
    // `spawn_kernel_thread`.
    let entry: fn() = unsafe { core::mem::transmute(entry_addr as usize) };
    entry();
    exit_current_thread();
}

#[unsafe(no_mangle)]
extern "C" fn user_thread_rust_entry() -> ! {
    let (entry_ip, user_rsp, kstack_top, user_gs) = {
        let sched = SCHEDULER.lock_irqsave();
        let t = &sched.threads[sched.current_idx];
        (
            t.user_entry_ip,
            t.user_initial_rsp,
            t.arch.kernel_stack_top,
            t.arch.user_gs_base,
        )
    };

    // SAFETY: The scheduler already loaded this thread's `CR3`, `FS_BASE`, and
    // active personality before switching here; `entry_ip` and `user_rsp` were
    // validated by the binary loader.
    unsafe {
        syscall::enter_user_mode(entry_ip, user_rsp, kstack_top, user_gs);
    }
}

#[unsafe(no_mangle)]
extern "C" fn fork_child_rust_entry() -> ! {
    let (frame, kstack_top, user_gs) = {
        let mut sched = SCHEDULER.lock_irqsave();
        let idx = sched.current_idx;
        let t = &mut sched.threads[idx];
        let frame = t.fork_frame.take().unwrap_or_default();
        (frame, t.arch.kernel_stack_top, t.arch.user_gs_base)
    };

    // SAFETY: `frame` is a cloned Ring 3 syscall TrapFrame with `rax = 0`.
    unsafe {
        syscall::enter_user_from_trap_frame(frame, kstack_top, user_gs);
    }
}

struct SwitchPlan {
    old_ctx: *mut CpuContext,
    new_ctx: *const CpuContext,
    old_fpu: *mut FxSaveArea,
    new_fpu: *const FxSaveArea,
    old_pml4: PhysAddr,
    new_pml4: PhysAddr,
    new_rsp0: u64,
    new_fs: u64,
    new_gs: u64,
    new_personality: PersonalityId,
}

struct Scheduler {
    initialized: bool,
    processes: Vec<Arc<Process>>,
    threads: Vec<Box<Thread>>,
    ready_queue: VecDeque<usize>,
    current_idx: usize,
}

impl Scheduler {
    const fn new() -> Self {
        Self {
            initialized: false,
            processes: Vec::new(),
            threads: Vec::new(),
            ready_queue: VecDeque::new(),
            current_idx: 0,
        }
    }
}

static NEXT_PID: AtomicU64 = AtomicU64::new(0);
static NEXT_TID: AtomicU64 = AtomicU64::new(0);
static CONTEXT_SWITCHES: AtomicU64 = AtomicU64::new(0);
static PREEMPT_ENABLED: AtomicBool = AtomicBool::new(false);
static PREEMPT_COUNT: AtomicU64 = AtomicU64::new(0);
static SCHEDULER: SpinLock<Scheduler> = SpinLock::new(Scheduler::new());

#[inline]
fn save_flags_and_cli() -> bool {
    let rflags: u64;
    // SAFETY: Reading RFLAGS and executing `cli` in CPL0 is valid.
    unsafe {
        asm!(
            "pushfq",
            "pop {}",
            "cli",
            out(reg) rflags,
            options(nomem, preserves_flags),
        );
    }
    (rflags & (1 << 9)) != 0
}

#[inline]
fn restore_if(was_enabled: bool) {
    if was_enabled {
        // SAFETY: Restoring IF in CPL0 is valid.
        unsafe {
            asm!("sti", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Initializes the scheduler with kernel process 0 and the bootstrap thread 0.
pub fn init() -> Result<(ProcessId, ThreadId), KernelError> {
    let mut sched = SCHEDULER.lock_irqsave();
    if sched.initialized {
        return Ok((ProcessId(0), ThreadId(0)));
    }

    let pid = ProcessId(NEXT_PID.fetch_add(1, Ordering::Relaxed));
    let tid = ThreadId(NEXT_TID.fetch_add(1, Ordering::Relaxed));

    let kernel_proc = Arc::new(Process::new_kernel_process(pid));
    let boot_thread = Box::new(Thread {
        tid,
        pid,
        process: Arc::clone(&kernel_proc),
        state: ThreadState::Running,
        arch: ThreadArchState::default(),
        clear_child_tid: 0,
        exit_code: 0,
        user_entry_ip: 0,
        user_initial_rsp: 0,
        fork_frame: None,
        _kernel_stack: Vec::new(),
    });

    sched.processes.push(kernel_proc);
    sched.threads.push(boot_thread);
    sched.current_idx = 0;
    sched.initialized = true;

    Ok((pid, tid))
}

/// Spawns a new kernel thread under kernel process 0 and enqueues it as `Ready`.
pub fn spawn_kernel_thread(entry: fn()) -> Result<ThreadId, KernelError> {
    let mut sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return Err(KernelError::InvalidArgument);
    }

    let tid = ThreadId(NEXT_TID.fetch_add(1, Ordering::Relaxed));
    let kernel_proc = Arc::clone(&sched.processes[0]);
    let mut stack = vec![0u8; KERNEL_STACK_SIZE];

    let stack_end = (stack.as_mut_ptr() as usize) + stack.len();
    let stack_top = (stack_end & !0xF) as u64;
    let initial_rsp = stack_top - 8;

    // SAFETY: `initial_rsp` lies within the freshly allocated 16 KiB `stack`.
    unsafe {
        core::ptr::write(
            initial_rsp as *mut u64,
            kernel_thread_trampoline as *const () as u64,
        );
    }

    let mut arch = ThreadArchState::default();
    arch.kernel_stack_top = stack_top;
    arch.kernel_ctx.rsp = initial_rsp;
    arch.kernel_ctx.r12 = entry as usize as u64;

    let idx = sched.threads.len();
    sched.threads.push(Box::new(Thread {
        tid,
        pid: ProcessId(0),
        process: kernel_proc,
        state: ThreadState::Ready,
        arch,
        clear_child_tid: 0,
        exit_code: 0,
        user_entry_ip: 0,
        user_initial_rsp: 0,
        fork_frame: None,
        _kernel_stack: stack,
    }));
    sched.ready_queue.push_back(idx);

    Ok(tid)
}

/// Pre-allocates a unique `(ProcessId, ThreadId)` pair before constructing
/// personality runtime structures (e.g. initial thread IDs) so they are
/// populated in memory before the thread enters `ready_queue`.
pub fn alloc_pid_tid() -> (ProcessId, ThreadId) {
    let pid = ProcessId(NEXT_PID.fetch_add(1, Ordering::Relaxed));
    let tid = ThreadId(NEXT_TID.fetch_add(1, Ordering::Relaxed));
    (pid, tid)
}

/// Spawns a new isolated Ring 3 user process and enqueues its main thread as `Ready`.
#[allow(dead_code)]
pub fn spawn_user_process(
    personality: PersonalityId,
    pml4_phys: PhysAddr,
    entry_ip: u64,
    user_rsp: u64,
    user_gs_base: u64,
    brk_start: u64,
    objects: ObjectTable,
) -> Result<ProcessId, KernelError> {
    let (pid, tid) = alloc_pid_tid();
    spawn_user_process_with_ids(
        pid,
        tid,
        personality,
        pml4_phys,
        entry_ip,
        user_rsp,
        user_gs_base,
        brk_start,
        None,
        objects,
    )
}

/// Spawns a new isolated Ring 3 user process with pre-allocated `(pid, tid)` and
/// optional `(demand_stack_base, demand_stack_len)` growth VMA registered prior to scheduling.
#[allow(clippy::too_many_arguments)]
pub fn spawn_user_process_with_ids(
    pid: ProcessId,
    tid: ThreadId,
    personality: PersonalityId,
    pml4_phys: PhysAddr,
    entry_ip: u64,
    user_rsp: u64,
    user_gs_base: u64,
    brk_start: u64,
    demand_stack: Option<(u64, usize)>,
    objects: ObjectTable,
) -> Result<ProcessId, KernelError> {
    use crate::mm::VirtAddr;
    use crate::mm::vma::{VmaBacking, VmaPerms};

    let proc_obj = Process::new_user_process(pid, personality, pml4_phys, brk_start, objects);
    if let Some((sbase, slen)) = demand_stack {
        let _ = proc_obj.address_space.lock_irqsave().reserve_demand_paged(
            Some(VirtAddr(sbase)),
            slen,
            VmaPerms::READ | VmaPerms::WRITE | VmaPerms::USER,
            VmaBacking::Anonymous,
        );
    }
    let proc_arc = Arc::new(proc_obj);

    let mut sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return Err(KernelError::InvalidArgument);
    }

    let mut stack = vec![0u8; KERNEL_STACK_SIZE];
    let stack_end = (stack.as_mut_ptr() as usize) + stack.len();
    let stack_top = (stack_end & !0xF) as u64;
    let initial_rsp = stack_top - 8;

    // SAFETY: `initial_rsp` lies within the freshly allocated 64 KiB `stack`.
    unsafe {
        core::ptr::write(
            initial_rsp as *mut u64,
            user_thread_trampoline as *const () as u64,
        );
    }

    let mut arch = ThreadArchState::default();
    arch.kernel_stack_top = stack_top;
    arch.kernel_ctx.rsp = initial_rsp;
    arch.user_gs_base = user_gs_base;

    let idx = sched.threads.len();
    sched.processes.push(Arc::clone(&proc_arc));
    sched.threads.push(Box::new(Thread {
        tid,
        pid,
        process: proc_arc,
        state: ThreadState::Ready,
        arch,
        clear_child_tid: 0,
        exit_code: 0,
        user_entry_ip: entry_ip,
        user_initial_rsp: user_rsp,
        fork_frame: None,
        _kernel_stack: stack,
    }));
    sched.ready_queue.push_back(idx);

    Ok(pid)
}

/// Spawns a new Ring 3 user thread inside the calling thread's `Arc<Process>`,
/// sharing its `pml4`, `AddressSpace`, `ObjectTable`, and working directory,
/// while maintaining independent `TrapFrame`, kernel stack, FPU/SSE state,
/// `user_fs_base`, `user_gs_base`, and `clear_child_tid`.
#[allow(dead_code)]
pub fn spawn_user_thread_with_frame(
    child_frame: TrapFrame,
    user_fs_base: u64,
    user_gs_base: u64,
    clear_child_tid: u64,
) -> Result<ThreadId, KernelError> {
    let tid = ThreadId(NEXT_TID.fetch_add(1, Ordering::Relaxed));
    spawn_user_thread_with_tid_and_frame(
        tid,
        child_frame,
        user_fs_base,
        user_gs_base,
        clear_child_tid,
    )?;
    Ok(tid)
}

/// Allocates a fresh `ThreadId` before constructing per-thread user-space control
/// blocks (such as a thread's `TEB` on Windows).
pub fn alloc_tid() -> ThreadId {
    ThreadId(NEXT_TID.fetch_add(1, Ordering::Relaxed))
}

/// Spawns a new Ring 3 user thread inside the calling thread's `Arc<Process>`
/// using a pre-allocated `tid`.
pub fn spawn_user_thread_with_tid_and_frame(
    tid: ThreadId,
    child_frame: TrapFrame,
    user_fs_base: u64,
    user_gs_base: u64,
    clear_child_tid: u64,
) -> Result<(), KernelError> {
    let mut child_fpu = FxSaveArea::new_clean();
    // SAFETY: `child_fpu` is 16-byte aligned and SSE/FXSR is enabled.
    unsafe {
        context::fxsave(&mut child_fpu);
    }

    let mut stack = vec![0u8; KERNEL_STACK_SIZE];
    let stack_end = (stack.as_mut_ptr() as usize) + stack.len();
    let stack_top = (stack_end & !0xF) as u64;
    let initial_rsp = stack_top - 8;

    // SAFETY: `initial_rsp` lies within the freshly allocated 64 KiB `stack`.
    unsafe {
        core::ptr::write(
            initial_rsp as *mut u64,
            fork_child_trampoline as *const () as u64,
        );
    }

    let mut arch = ThreadArchState::default();
    arch.kernel_stack_top = stack_top;
    arch.kernel_ctx.rsp = initial_rsp;
    arch.user_fs_base = user_fs_base;
    arch.user_gs_base = user_gs_base;
    arch.fpu = child_fpu;

    let mut sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return Err(KernelError::InvalidArgument);
    }
    let proc_arc = Arc::clone(&sched.threads[sched.current_idx].process);
    if proc_arc.exited.load(Ordering::Acquire) {
        return Err(KernelError::InvalidArgument);
    }
    let pid = proc_arc.pid;
    proc_arc.live_threads.fetch_add(1, Ordering::AcqRel);

    let idx = sched.threads.len();
    sched.threads.push(Box::new(Thread {
        tid,
        pid,
        process: proc_arc,
        state: ThreadState::Ready,
        arch,
        clear_child_tid,
        exit_code: 0,
        user_entry_ip: 0,
        user_initial_rsp: 0,
        fork_frame: Some(child_frame),
        _kernel_stack: stack,
    }));
    sched.ready_queue.push_back(idx);

    Ok(())
}

/// Sets the working directory of `pid` prior to or during execution.
pub fn set_process_cwd(pid: ProcessId, cwd: String) {
    let sched = SCHEDULER.lock_irqsave();
    if let Some(proc) = sched.processes.iter().find(|p| p.pid == pid) {
        *proc.cwd.lock_irqsave() = cwd;
    }
}

/// Records the normalized executable VFS path for `pid` (exposed via `/proc/<pid>/exe`).
pub fn set_process_exe_path(pid: ProcessId, exe_path: String) {
    let sched = SCHEDULER.lock_irqsave();
    if let Some(proc) = sched.processes.iter().find(|p| p.pid == pid) {
        *proc.exe_path.lock_irqsave() = exe_path;
    }
}

/// Looks up a live (non-exited) `Arc<Process>` by `pid`.
pub fn find_process(pid: ProcessId) -> Option<Arc<Process>> {
    let sched = SCHEDULER.lock_irqsave();
    sched
        .processes
        .iter()
        .find(|p| p.pid == pid && !p.exited.load(Ordering::Acquire))
        .cloned()
}

/// Looks up any `Arc<Process>` by `pid` (including exited/reaped processes for
/// `GetExitCodeProcess`).
pub fn find_process_any(pid: ProcessId) -> Option<Arc<Process>> {
    let sched = SCHEDULER.lock_irqsave();
    sched.processes.iter().find(|p| p.pid == pid).cloned()
}

/// Extended fork parameters supporting custom child stack, TLS base, and
/// `clear_child_tid` (`clone(2)` without `CLONE_THREAD`).
pub struct ForkOptions {
    pub child_rdx: Option<u64>,
    pub clear_carry: bool,
    pub child_rsp: Option<u64>,
    pub child_fs_base: Option<u64>,
    pub clear_child_tid: u64,
}

/// Forks the currently running user process, deep-cloning its user address space,
/// object table, FPU/SSE state, TLS bases, and `TrapFrame` (with `rax = 0` in child).
pub fn fork_current_process(parent_frame: &TrapFrame) -> Result<ProcessId, KernelError> {
    fork_current_process_with_ret2(parent_frame, None, false)
}

/// Forks the currently running user process, optionally setting secondary return
/// register `rdx` and clearing `RFLAGS.CF` in the child `TrapFrame`.
pub fn fork_current_process_with_ret2(
    parent_frame: &TrapFrame,
    child_rdx: Option<u64>,
    clear_carry: bool,
) -> Result<ProcessId, KernelError> {
    fork_current_process_ex(
        parent_frame,
        ForkOptions {
            child_rdx,
            clear_carry,
            child_rsp: None,
            child_fs_base: None,
            clear_child_tid: 0,
        },
        |_, _, _| Ok(()),
    )
}

/// Forks the currently running user process with `ForkOptions` and executes
/// `pre_enqueue(child_pid, child_tid, child_pml4)` before making the child runnable.
pub fn fork_current_process_ex<F>(
    parent_frame: &TrapFrame,
    opts: ForkOptions,
    pre_enqueue: F,
) -> Result<ProcessId, KernelError>
where
    F: FnOnce(ProcessId, ThreadId, PhysAddr) -> Result<(), KernelError>,
{
    let (parent_proc, parent_fs, parent_gs) = {
        let sched = SCHEDULER.lock_irqsave();
        if !sched.initialized {
            return Err(KernelError::InvalidArgument);
        }
        let t = &sched.threads[sched.current_idx];
        (
            Arc::clone(&t.process),
            t.arch.user_fs_base,
            t.arch.user_gs_base,
        )
    };

    let parent_pml4 = parent_proc.pml4();
    let (child_pml4, child_space) = {
        let parent_space = parent_proc.address_space.lock_irqsave();
        let cpml4 = paging::clone_user_pml4(parent_pml4)?;
        (cpml4, parent_space.clone_with_pml4(cpml4))
    };
    let child_objects = parent_proc.objects.lock_irqsave().clone();
    let brk_start = parent_proc.brk_start.load(Ordering::Acquire);
    let brk_current = parent_proc.brk_current.load(Ordering::Acquire);
    let personality = parent_proc.personality_id();

    let mut child_fpu = FxSaveArea::new_clean();
    // SAFETY: `child_fpu` is 16-byte aligned and SSE/FXSR is enabled.
    unsafe {
        context::fxsave(&mut child_fpu);
    }

    let mut child_frame = *parent_frame;
    child_frame.rax = 0;
    if let Some(rdx) = opts.child_rdx {
        child_frame.rdx = rdx;
    }
    if let Some(rsp) = opts.child_rsp {
        child_frame.rsp = rsp;
    }
    if opts.clear_carry {
        child_frame.rflags &= !1;
    }

    let pid = ProcessId(NEXT_PID.fetch_add(1, Ordering::Relaxed));
    let tid = ThreadId(NEXT_TID.fetch_add(1, Ordering::Relaxed));

    if let Err(err) = pre_enqueue(pid, tid, child_pml4) {
        let _ = paging::destroy_user_pml4(child_pml4);
        return Err(err);
    }

    let mut sched = SCHEDULER.lock_irqsave();
    let child_cwd = parent_proc.cwd.lock_irqsave().clone();
    let child_exe = parent_proc.exe_path.lock_irqsave().clone();
    let child_sig_mask = parent_proc.sig_mask.load(Ordering::Acquire);
    let child_sig_actions = *parent_proc.sig_actions.lock_irqsave();
    let child_alt_stack = *parent_proc.alt_stack.lock_irqsave();
    let child_proc = Arc::new(Process {
        pid,
        personality: AtomicU8::new(personality.0),
        pml4_phys: AtomicU64::new(child_pml4.as_u64()),
        address_space: SpinLock::new(child_space),
        objects: SpinLock::new(child_objects),
        cwd: SpinLock::new(child_cwd),
        exe_path: SpinLock::new(child_exe),
        sig_mask: AtomicU64::new(child_sig_mask),
        sig_pending: AtomicU64::new(0),
        sig_actions: SpinLock::new(child_sig_actions),
        alt_stack: SpinLock::new(child_alt_stack),
        brk_start: AtomicU64::new(brk_start),
        brk_current: AtomicU64::new(brk_current),
        live_threads: AtomicUsize::new(1),
        exit_code: AtomicI64::new(0),
        term_signal: AtomicU8::new(0),
        exited: AtomicBool::new(false),
        reaped: AtomicBool::new(false),
    });

    let mut stack = vec![0u8; KERNEL_STACK_SIZE];
    let stack_end = (stack.as_mut_ptr() as usize) + stack.len();
    let stack_top = (stack_end & !0xF) as u64;
    let initial_rsp = stack_top - 8;

    // SAFETY: `initial_rsp` lies within the freshly allocated 64 KiB `stack`.
    unsafe {
        core::ptr::write(
            initial_rsp as *mut u64,
            fork_child_trampoline as *const () as u64,
        );
    }

    let mut arch = ThreadArchState::default();
    arch.kernel_stack_top = stack_top;
    arch.kernel_ctx.rsp = initial_rsp;
    arch.user_fs_base = opts.child_fs_base.unwrap_or(parent_fs);
    arch.user_gs_base = parent_gs;
    arch.fpu = child_fpu;

    let idx = sched.threads.len();
    sched.processes.push(Arc::clone(&child_proc));
    sched.threads.push(Box::new(Thread {
        tid,
        pid,
        process: child_proc,
        state: ThreadState::Ready,
        arch,
        clear_child_tid: opts.clear_child_tid,
        exit_code: 0,
        user_entry_ip: 0,
        user_initial_rsp: 0,
        fork_frame: Some(child_frame),
        _kernel_stack: stack,
    }));
    sched.ready_queue.push_back(idx);

    Ok(pid)
}

/// Replaces the current process's image, address space, and ABI personality
/// (supporting cross-personality `execve`, e.g. Linux -> Windows), and jumps
/// directly into Ring 3 at `(entry_ip, user_rsp)`.
pub fn exec_replace_current(
    personality: PersonalityId,
    new_pml4: PhysAddr,
    entry_ip: u64,
    user_rsp: u64,
    user_gs_base: u64,
    brk_start: u64,
    demand_stack: Option<(u64, usize)>,
) -> ! {
    use crate::mm::VirtAddr;
    use crate::mm::vma::{VmaBacking, VmaPerms};

    let mut new_space = AddressSpace::from_pml4(new_pml4);
    if let Some((sbase, slen)) = demand_stack {
        let _ = new_space.reserve_demand_paged(
            Some(VirtAddr(sbase)),
            slen,
            VmaPerms::READ | VmaPerms::WRITE | VmaPerms::USER,
            VmaBacking::Anonymous,
        );
    }

    let (proc_arc, old_pml4, kstack_top) = {
        let mut sched = SCHEDULER.lock_irqsave();
        let idx = sched.current_idx;
        let cur_pid = sched.threads[idx].pid;
        // Terminate any sibling threads belonging to the process calling `execve`.
        for (tidx, peer) in sched.threads.iter_mut().enumerate() {
            if tidx != idx && peer.pid == cur_pid {
                peer.state = ThreadState::Exited;
            }
        }
        let sched_ref = &mut *sched;
        let threads_ref = &sched_ref.threads;
        sched_ref
            .ready_queue
            .retain(|&qidx| qidx == idx || threads_ref[qidx].pid != cur_pid);

        let t = &mut sched_ref.threads[idx];
        let old = t.process.pml4();
        let proc_arc = Arc::clone(&t.process);
        t.process.live_threads.store(1, Ordering::Release);
        t.process
            .personality
            .store(personality.0, Ordering::Release);
        t.process
            .pml4_phys
            .store(new_pml4.as_u64(), Ordering::Release);
        *t.process.address_space.lock_irqsave() = new_space;
        t.process.brk_start.store(brk_start, Ordering::Release);
        t.process.brk_current.store(brk_start, Ordering::Release);
        t.process.sig_pending.store(0, Ordering::Release);
        *t.process.alt_stack.lock_irqsave() = (0, 2, 0);
        {
            let mut acts = t.process.sig_actions.lock_irqsave();
            for slot in acts.iter_mut() {
                // Reset custom user-space handlers (> 1) on exec while preserving SIG_IGN (1).
                if slot.0 > 1 {
                    *slot = (0, 0, 0, 0);
                }
            }
        }
        t.clear_child_tid = 0;
        t.arch.user_fs_base = 0;
        t.arch.user_gs_base = user_gs_base;
        t.arch.fpu = FxSaveArea::new_clean();
        (proc_arc, old, t.arch.kernel_stack_top)
    };

    proc_arc.objects.lock_irqsave().close_cloexec();

    let clean_fpu = FxSaveArea::new_clean();
    syscall::set_active_personality(personality.0);
    context::write_fs_base(0);
    // SAFETY: `clean_fpu` is 16-byte aligned, `new_pml4` clones all higher-half
    // kernel mappings, and `(entry_ip, user_rsp)` are validated Ring 3 addresses.
    unsafe {
        context::fxrstor(&clean_fpu);
        paging::switch_address_space(new_pml4);
    }
    // Reclaim the replaced address space now that `CR3` points to `new_pml4`.
    if old_pml4 != new_pml4 {
        let _ = paging::destroy_user_pml4(old_pml4);
    }
    // SAFETY: `new_pml4` is active and `(entry_ip, user_rsp)` are valid Ring 3 targets.
    unsafe {
        syscall::enter_user_mode(entry_ip, user_rsp, kstack_top, user_gs_base);
    }
}

/// Returns the `Arc<Process>` of the currently running thread.
pub fn current_process() -> Option<Arc<Process>> {
    let sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return None;
    }
    Some(Arc::clone(&sched.threads[sched.current_idx].process))
}

/// Returns the `ThreadId` of the currently running thread.
pub fn current_tid() -> ThreadId {
    let sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return ThreadId(0);
    }
    sched.threads[sched.current_idx].tid
}

/// Returns the current thread's 16-byte-aligned kernel stack top.
pub fn current_kernel_stack_top() -> u64 {
    let sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return 0;
    }
    sched.threads[sched.current_idx].arch.kernel_stack_top
}

/// Updates the current thread's saved `user_fs_base` and writes `IA32_FS_BASE`.
pub fn set_current_fs_base(addr: u64) {
    {
        let mut sched = SCHEDULER.lock_irqsave();
        if sched.initialized {
            let idx = sched.current_idx;
            sched.threads[idx].arch.user_fs_base = addr;
        }
    }
    context::write_fs_base(addr);
}

/// Returns the current thread's saved `user_fs_base`.
pub fn current_fs_base() -> u64 {
    let sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return 0;
    }
    sched.threads[sched.current_idx].arch.user_fs_base
}

/// Returns the current thread's saved `user_gs_base`.
pub fn current_gs_base() -> u64 {
    let sched = SCHEDULER.lock_irqsave();
    if !sched.initialized {
        return 0;
    }
    sched.threads[sched.current_idx].arch.user_gs_base
}

/// Updates the current thread's `clear_child_tid` user-space address (cleared
/// to `0u32` and woken via `sync::wait::wake_user_addr` when this thread exits).
pub fn set_current_clear_child_tid(uaddr: u64) {
    let mut sched = SCHEDULER.lock_irqsave();
    if sched.initialized {
        let idx = sched.current_idx;
        sched.threads[idx].clear_child_tid = uaddr;
    }
}

/// Returns `true` if a live thread `tid` belongs to `pid`.
pub fn thread_exists_in_process(pid: ProcessId, tid: ThreadId) -> bool {
    let sched = SCHEDULER.lock_irqsave();
    sched
        .threads
        .iter()
        .any(|t| t.pid == pid && t.tid == tid && t.state != ThreadState::Exited)
}

/// Reaps an exited process, reclaiming its user PML4, leaf frames, handle table,
/// and thread kernel stacks. Returns `Some((exit_code, term_signal, freed_frames))` once.
pub fn reap_process_ex(pid: ProcessId) -> Option<(i64, u8, usize)> {
    let (proc_arc, pml4_to_free) = {
        let mut sched = SCHEDULER.lock_irqsave();
        let proc_arc = Arc::clone(sched.processes.iter().find(|p| p.pid == pid)?);
        if !proc_arc.exited.load(Ordering::Acquire) {
            return None;
        }
        // Ensure no thread of `pid` is still executing on CPU before destroying its PML4.
        if sched
            .threads
            .iter()
            .any(|t| t.pid == pid && t.state == ThreadState::Running)
        {
            return None;
        }
        if proc_arc.reaped.swap(true, Ordering::AcqRel) {
            return Some((
                proc_arc.exit_code.load(Ordering::Acquire),
                proc_arc.term_signal.load(Ordering::Acquire),
                0,
            ));
        }
        // Release exited threads' kernel stacks belonging to this process.
        for t in sched.threads.iter_mut() {
            if t.pid == pid && t.state == ThreadState::Exited {
                t._kernel_stack = Vec::new();
            }
        }
        let pml4 = proc_arc.pml4();
        let kernel_pml4 = sched.processes[0].pml4();
        let to_free = if pml4 != kernel_pml4 {
            proc_arc.pml4_phys.store(0, Ordering::Release);
            Some(pml4)
        } else {
            None
        };
        (proc_arc, to_free)
    };

    // Drop handles and VMA metadata outside scheduler lock.
    *proc_arc.objects.lock_irqsave() = ObjectTable::new(0);
    let freed = match pml4_to_free {
        Some(pml4) => paging::destroy_user_pml4(pml4).unwrap_or(0),
        None => 0,
    };
    Some((
        proc_arc.exit_code.load(Ordering::Acquire),
        proc_arc.term_signal.load(Ordering::Acquire),
        freed,
    ))
}

/// Reaps an exited process, returning `Some((exit_code, freed_frames))` once.
pub fn reap_process(pid: ProcessId) -> Option<(i64, usize)> {
    reap_process_ex(pid).map(|(code, _sig, freed)| (code, freed))
}

/// Checks if `pid` has exited, returning `Some(exit_code)` once terminated.
#[allow(dead_code)]
pub fn poll_process_exit(pid: ProcessId) -> Option<i64> {
    let sched = SCHEDULER.lock_irqsave();
    let proc = sched.processes.iter().find(|p| p.pid == pid)?;
    if proc.exited.load(Ordering::Acquire) {
        Some(proc.exit_code.load(Ordering::Acquire))
    } else {
        None
    }
}

/// Total number of context switches performed since scheduler initialization.
pub fn context_switch_count() -> u64 {
    CONTEXT_SWITCHES.load(Ordering::Relaxed)
}

/// Enables or disables preemptive scheduling from Ring 3 LAPIC timer IRQs.
pub fn set_preemption(enabled: bool) {
    PREEMPT_ENABLED.store(enabled, Ordering::Release);
}

/// Returns the number of preemptive Ring 3 timer switches performed.
pub fn preempt_count() -> u64 {
    PREEMPT_COUNT.load(Ordering::Relaxed)
}

/// Called from the LAPIC timer IRQ handler when a Ring 3 user thread was
/// interrupted (so no kernel spinlocks are held).
pub fn on_timer_tick_from_user() {
    if !PREEMPT_ENABLED.load(Ordering::Acquire) {
        return;
    }
    PREEMPT_COUNT.fetch_add(1, Ordering::Relaxed);
    yield_now();
}

/// Applies architectural state for `plan` and performs the low-level context switch.
///
/// # Safety
/// Must be called with interrupts masked (`cli`) and `SCHEDULER` lock released.
unsafe fn execute_switch(plan: SwitchPlan) {
    CONTEXT_SWITCHES.fetch_add(1, Ordering::Relaxed);

    // SAFETY: Both `old_fpu` and `new_fpu` reside inside 16-byte-aligned
    // `Box<Thread>` allocations and SSE/FXSR is enabled at boot.
    unsafe {
        context::fxsave(plan.old_fpu);
        context::fxrstor(plan.new_fpu);
    }

    if plan.new_rsp0 != 0 {
        gdt::set_kernel_stack(plan.new_rsp0);
        syscall::set_kernel_rsp(plan.new_rsp0);
    }
    syscall::set_active_personality(plan.new_personality.0);
    context::write_fs_base(plan.new_fs);
    context::write_user_gs_base(plan.new_gs);

    if plan.old_pml4 != plan.new_pml4 {
        // SAFETY: `plan.new_pml4` clones all higher-half kernel mappings.
        unsafe {
            paging::switch_address_space(plan.new_pml4);
        }
    }
    // SAFETY: Both `old_ctx` and `new_ctx` reside in stable `Box<Thread>` heap allocations.
    unsafe {
        context::switch_context(plan.old_ctx, plan.new_ctx);
    }
}

/// Cooperatively yields the CPU to the next `Ready` thread in round-robin order.
pub fn yield_now() {
    let _ = yield_now_switched();
}

/// Cooperatively yields the CPU and returns `true` if another `Ready` thread was scheduled.
pub fn yield_now_switched() -> bool {
    let irq_was_enabled = save_flags_and_cli();

    let plan: Option<SwitchPlan> = {
        let mut sched = SCHEDULER.lock();
        if !sched.initialized {
            None
        } else if let Some(next_idx) = sched.ready_queue.pop_front() {
            let old_idx = sched.current_idx;
            if old_idx == next_idx {
                None
            } else {
                if sched.threads[old_idx].state == ThreadState::Running {
                    sched.threads[old_idx].state = ThreadState::Ready;
                    sched.ready_queue.push_back(old_idx);
                }
                sched.threads[next_idx].state = ThreadState::Running;
                sched.current_idx = next_idx;

                let old_pml4 = sched.threads[old_idx].process.pml4();
                let new_pml4 = sched.threads[next_idx].process.pml4();
                let new_personality = sched.threads[next_idx].process.personality_id();
                let old_ctx: *mut CpuContext = &mut sched.threads[old_idx].arch.kernel_ctx;
                let old_fpu: *mut FxSaveArea = &mut sched.threads[old_idx].arch.fpu;
                let new_arch = &sched.threads[next_idx].arch;
                let new_ctx: *const CpuContext = &new_arch.kernel_ctx;
                let new_fpu: *const FxSaveArea = &new_arch.fpu;

                Some(SwitchPlan {
                    old_ctx,
                    new_ctx,
                    old_fpu,
                    new_fpu,
                    old_pml4,
                    new_pml4,
                    new_rsp0: new_arch.kernel_stack_top,
                    new_fs: new_arch.user_fs_base,
                    new_gs: new_arch.user_gs_base,
                    new_personality,
                })
            }
        } else {
            None
        }
    };

    let switched = plan.is_some();
    if let Some(plan) = plan {
        // SAFETY: Interrupts are disabled and `SCHEDULER` lock is released.
        unsafe {
            execute_switch(plan);
        }
    }

    restore_if(irq_was_enabled);
    switched
}

/// Yields to peer runnable threads, periodically executing one safe `sti; hlt; cli`
/// cycle when idle or waiting so LAPIC timer ticks advance deterministically.
pub fn park_or_yield_step(spins: &mut u32) {
    let switched = yield_now_switched();
    *spins = spins.wrapping_add(1);
    if !switched || (*spins & 0x7) == 0 {
        let irq_was_enabled = save_flags_and_cli();
        // SAFETY: Running in CPL0 on a valid kernel stack with no spinlocks held
        // and `GS_BASE` pointing to kernel `PerCpu`.
        unsafe {
            asm!("sti", "hlt", "cli", options(nomem, nostack));
        }
        restore_if(irq_was_enabled);
    }
}

/// Marks the current process and all of its sibling threads as exited with `status`,
/// drops its open handles immediately (delivering pipe EOF / `BrokenPipe` to peers),
/// and terminates the calling thread.
pub fn exit_current_process(status: i32) -> ! {
    exit_current_process_inner(0, status)
}

/// Terminates the current process due to an unhandled fault or fatal signal `sig` (`1..=64`).
pub fn exit_current_process_signaled(sig: u8, status: i32) -> ! {
    exit_current_process_inner(sig, status)
}

fn exit_current_process_inner(term_sig: u8, status: i32) -> ! {
    let proc_opt = {
        let mut sched = SCHEDULER.lock_irqsave();
        if sched.initialized {
            let cur_idx = sched.current_idx;
            let pid = sched.threads[cur_idx].pid;
            let proc_arc = Arc::clone(&sched.threads[cur_idx].process);
            proc_arc
                .exit_code
                .store(i64::from(status), Ordering::Release);
            proc_arc.term_signal.store(term_sig, Ordering::Release);
            proc_arc.live_threads.store(0, Ordering::Release);
            proc_arc.exited.store(true, Ordering::Release);
            sched.threads[cur_idx].exit_code = status;
            for (idx, t) in sched.threads.iter_mut().enumerate() {
                if idx != cur_idx && t.pid == pid {
                    t.state = ThreadState::Exited;
                }
            }
            let sched_ref = &mut *sched;
            let threads_ref = &sched_ref.threads;
            sched_ref
                .ready_queue
                .retain(|&qidx| threads_ref[qidx].pid != pid);
            Some(proc_arc)
        } else {
            None
        }
    };
    if let Some(proc) = proc_opt {
        proc.address_space.lock_irqsave().flush_all_shared();
        *proc.objects.lock_irqsave() = ObjectTable::new(0);
    }
    exit_current_thread();
}

/// Terminates only the calling user thread (`SYS_EXIT` / `ExitThread`), performing
/// `clear_child_tid` zeroing + address-wait wakeup when configured, and terminating
/// the owning `Process` only if this was its last live thread.
pub fn exit_current_user_thread(status: i32) -> ! {
    let clear_tid = {
        let mut sched = SCHEDULER.lock_irqsave();
        if sched.initialized {
            let idx = sched.current_idx;
            sched.threads[idx].exit_code = status;
            let ptr = sched.threads[idx].clear_child_tid;
            sched.threads[idx].clear_child_tid = 0;
            ptr
        } else {
            0
        }
    };

    if clear_tid != 0 {
        let _ = crate::mm::uaccess::copy_to_user(clear_tid, &0u32.to_le_bytes());
        let _ = crate::sync::wait::wake_user_addr(clear_tid, 4, 1);
    }

    let last_proc = {
        let sched = SCHEDULER.lock_irqsave();
        if sched.initialized {
            let proc_arc = Arc::clone(&sched.threads[sched.current_idx].process);
            let prev = proc_arc.live_threads.fetch_sub(1, Ordering::AcqRel);
            if prev <= 1 && !proc_arc.exited.load(Ordering::Acquire) {
                proc_arc
                    .exit_code
                    .store(i64::from(status), Ordering::Release);
                proc_arc.exited.store(true, Ordering::Release);
                Some(proc_arc)
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(proc) = last_proc {
        proc.address_space.lock_irqsave().flush_all_shared();
        *proc.objects.lock_irqsave() = ObjectTable::new(0);
    }
    exit_current_thread();
}

/// Terminates the current thread and switches to the next ready thread.
pub fn exit_current_thread() -> ! {
    let _ = save_flags_and_cli();

    let plan: Option<SwitchPlan> = {
        let mut sched = SCHEDULER.lock();
        let old_idx = sched.current_idx;
        sched.threads[old_idx].state = ThreadState::Exited;

        if let Some(next_idx) = sched.ready_queue.pop_front() {
            sched.threads[next_idx].state = ThreadState::Running;
            sched.current_idx = next_idx;

            let old_pml4 = sched.threads[old_idx].process.pml4();
            let new_pml4 = sched.threads[next_idx].process.pml4();
            let new_personality = sched.threads[next_idx].process.personality_id();
            let old_ctx: *mut CpuContext = &mut sched.threads[old_idx].arch.kernel_ctx;
            let old_fpu: *mut FxSaveArea = &mut sched.threads[old_idx].arch.fpu;
            let new_arch = &sched.threads[next_idx].arch;
            let new_ctx: *const CpuContext = &new_arch.kernel_ctx;
            let new_fpu: *const FxSaveArea = &new_arch.fpu;

            Some(SwitchPlan {
                old_ctx,
                new_ctx,
                old_fpu,
                new_fpu,
                old_pml4,
                new_pml4,
                new_rsp0: new_arch.kernel_stack_top,
                new_fs: new_arch.user_fs_base,
                new_gs: new_arch.user_gs_base,
                new_personality,
            })
        } else {
            None
        }
    };

    if let Some(plan) = plan {
        // SAFETY: Interrupts are disabled and `SCHEDULER` lock is released.
        unsafe {
            execute_switch(plan);
        }
    }

    halt_loop();
}

/// Sleeps the calling thread for at least `ns` nanoseconds using calibrated
/// 100 Hz LAPIC timer ticks (`10_000_000 ns` per tick), yielding to peer threads.
pub fn sleep_ns(ns: u64) {
    if ns == 0 {
        yield_now();
        return;
    }
    let irq_was_enabled = save_flags_and_cli();
    let ticks_needed = ns.div_ceil(10_000_000);
    let target = crate::arch::x86_64::idt::timer_ticks().saturating_add(ticks_needed);
    while crate::arch::x86_64::idt::timer_ticks() < target {
        yield_now();
        if crate::arch::x86_64::idt::timer_ticks() >= target {
            break;
        }
        // Temporarily unmask interrupts for one `hlt` so the LAPIC timer ISR fires.
        // SAFETY: Running in CPL0 on a valid kernel stack with GS pointing to kernel PerCpu.
        unsafe {
            asm!("sti", "hlt", "cli", options(nomem, nostack));
        }
    }
    restore_if(irq_was_enabled);
}

/// Returns `true` if a live (non-reaped, non-exited) process with `pid` exists.
pub fn process_exists(pid: ProcessId) -> bool {
    let sched = SCHEDULER.lock_irqsave();
    sched
        .processes
        .iter()
        .any(|p| p.pid == pid && !p.exited.load(Ordering::Acquire))
}

/// Returns `true` if `pid` exists and has not yet been reaped.
pub fn has_unreaped_process(pid: ProcessId) -> bool {
    let sched = SCHEDULER.lock_irqsave();
    sched
        .processes
        .iter()
        .any(|p| p.pid == pid && !p.reaped.load(Ordering::Acquire))
}

static FOREGROUND_PID: AtomicU64 = AtomicU64::new(0);

pub fn foreground_pid() -> u64 {
    FOREGROUND_PID.load(Ordering::Acquire)
}

pub fn swap_foreground_pid(pid: u64) -> u64 {
    FOREGROUND_PID.swap(pid, Ordering::AcqRel)
}

/// Waits for `pid` to exit and reaps it, returning `(exit_code, term_signal)`.
pub fn wait_for_process_exit_ex(
    pid: ProcessId,
    timeout_ns: Option<u64>,
) -> Result<(i64, u8), KernelError> {
    if let Some((code, sig, _)) = reap_process_ex(pid) {
        return Ok((code, sig));
    }
    if !has_unreaped_process(pid) {
        return Err(KernelError::NotFound);
    }
    if timeout_ns == Some(0) {
        return Err(KernelError::TimedOut);
    }
    let prev_fg = if timeout_ns.is_none() {
        Some(swap_foreground_pid(pid.0))
    } else {
        None
    };
    let start = crate::arch::x86_64::idt::timer_ticks();
    let deadline = timeout_ns.map(|ns| start.saturating_add(ns.div_ceil(10_000_000).max(1)));
    let mut spins = 0u32;
    let res = loop {
        if let Some((code, sig, _)) = reap_process_ex(pid) {
            break Ok((code, sig));
        }
        if !has_unreaped_process(pid) {
            break Err(KernelError::NotFound);
        }
        if let Some(dl) = deadline
            && crate::arch::x86_64::idt::timer_ticks() >= dl
        {
            if let Some((code, sig, _)) = reap_process_ex(pid) {
                break Ok((code, sig));
            }
            break Err(KernelError::TimedOut);
        }
        park_or_yield_step(&mut spins);
    };
    if let Some(prev) = prev_fg {
        let _ = swap_foreground_pid(prev);
    }
    res
}

/// Waits for `pid` to exit and reaps it, optionally bounded by `timeout_ns`.
pub fn wait_for_process_exit(
    pid: ProcessId,
    timeout_ns: Option<u64>,
) -> Result<i64, KernelError> {
    wait_for_process_exit_ex(pid, timeout_ns).map(|(code, _sig)| code)
}

fn poll_thread_state(tid: ThreadId) -> Option<Option<i32>> {
    let sched = SCHEDULER.lock_irqsave();
    let t = sched.threads.iter().find(|t| t.tid == tid)?;
    if t.state == ThreadState::Exited || t.process.exited.load(Ordering::Acquire) {
        Some(Some(t.exit_code))
    } else {
        Some(None)
    }
}

/// Waits for `tid` to reach `ThreadState::Exited`, optionally bounded by `timeout_ns`.
/// Level-triggered: waiting on an already-exited `tid` succeeds immediately.
pub fn wait_for_thread_exit(
    tid: ThreadId,
    timeout_ns: Option<u64>,
) -> Result<i32, KernelError> {
    match poll_thread_state(tid) {
        Some(Some(code)) => return Ok(code),
        None => return Err(KernelError::NotFound),
        Some(None) => {}
    }
    if timeout_ns == Some(0) {
        return Err(KernelError::TimedOut);
    }
    let start = crate::arch::x86_64::idt::timer_ticks();
    let deadline = timeout_ns.map(|ns| start.saturating_add(ns.div_ceil(10_000_000).max(1)));
    let mut spins = 0u32;
    loop {
        match poll_thread_state(tid) {
            Some(Some(code)) => return Ok(code),
            None => return Err(KernelError::NotFound),
            Some(None) => {}
        }
        if let Some(dl) = deadline
            && crate::arch::x86_64::idt::timer_ticks() >= dl
        {
            if let Some(Some(code)) = poll_thread_state(tid) {
                return Ok(code);
            }
            return Err(KernelError::TimedOut);
        }
        park_or_yield_step(&mut spins);
    }
}

/// Marks a target process as exited (used by `kill(SIGKILL/SIGTERM)`).
#[allow(dead_code)]
pub fn kill_process(pid: ProcessId, status: i32) -> Result<(), KernelError> {
    kill_process_signaled(pid, 0, status)
}

/// Marks a target process as exited with `term_sig` and `status`.
pub fn kill_process_signaled(pid: ProcessId, term_sig: u8, status: i32) -> Result<(), KernelError> {
    if pid.0 == 0 {
        return Err(KernelError::PermissionDenied);
    }
    let proc_arc = {
        let mut sched = SCHEDULER.lock_irqsave();
        let Some(proc_arc) = sched
            .processes
            .iter()
            .find(|p| p.pid == pid && !p.exited.load(Ordering::Acquire))
            .cloned()
        else {
            return Err(KernelError::NotFound);
        };
        proc_arc
            .exit_code
            .store(i64::from(status), Ordering::Release);
        proc_arc.term_signal.store(term_sig, Ordering::Release);
        proc_arc.live_threads.store(0, Ordering::Release);
        proc_arc.exited.store(true, Ordering::Release);
        for t in sched.threads.iter_mut() {
            if t.pid == pid && t.state != ThreadState::Running {
                t.state = ThreadState::Exited;
            }
        }
        let sched_ref = &mut *sched;
        let threads = &sched_ref.threads;
        sched_ref.ready_queue.retain(|&idx| threads[idx].pid != pid);
        proc_arc
    };
    *proc_arc.objects.lock_irqsave() = ObjectTable::new(0);
    Ok(())
}

/// Delivers or queues a signal `sig` (`1..=64`) to `pid`:
/// - Uncatchable signal `9` terminates `pid` immediately.
/// - `handler == 1` (`SIG_IGN`) is ignored.
/// - `handler > 1` sets `sig_pending` bit `sig - 1` for Ring 3 handler delivery.
/// - `handler == 0` (`SIG_DFL`) either terminates `pid` (if `default_terminates`) or ignores it.
pub fn queue_or_terminate_signal(
    pid: ProcessId,
    sig: u8,
    default_terminates: bool,
    default_status: i32,
) -> Result<(), KernelError> {
    if pid.0 == 0 || sig == 0 || sig > 64 {
        return Err(KernelError::InvalidArgument);
    }
    if sig == 9 {
        let cur = current_process().map_or(0, |p| p.pid.0);
        if cur == pid.0 {
            exit_current_process_signaled(9, default_status);
        }
        return kill_process_signaled(pid, 9, default_status);
    }

    let proc_arc = find_process(pid).ok_or(KernelError::NotFound)?;
    if proc_arc.exited.load(Ordering::Acquire) {
        return Err(KernelError::NotFound);
    }
    let handler = proc_arc.sig_actions.lock_irqsave()[usize::from(sig)].0;
    if handler == 1 && sig != 19 {
        return Ok(());
    }
    if handler > 1 {
        proc_arc
            .sig_pending
            .fetch_or(1u64 << (sig - 1), Ordering::AcqRel);
        return Ok(());
    }
    if !default_terminates {
        return Ok(());
    }
    let cur = current_process().map_or(0, |p| p.pid.0);
    if cur == pid.0 {
        exit_current_process_signaled(sig, default_status);
    }
    kill_process_signaled(pid, sig, default_status)
}
