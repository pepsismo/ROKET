use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicU8, Ordering};

use crate::arch::x86_64::context::{self, TrapFrame};
use crate::arch::x86_64::gdt::{self, USER_CODE_SELECTOR, USER_DATA_SELECTOR};
use crate::sync::spinlock::SpinLock;

const IA32_EFER_MSR: u32 = 0xC000_0080;
const IA32_STAR_MSR: u32 = 0xC000_0081;
const IA32_LSTAR_MSR: u32 = 0xC000_0082;
const IA32_FMASK_MSR: u32 = 0xC000_0084;

const EFER_SCE_BIT: u64 = 1 << 0;
const RFLAGS_IF_BIT: u64 = 1 << 9;

/// `STAR[47:32]` = Kernel CS (`0x08`, SS = `0x10`).
/// `STAR[63:48]` = SYSRET base (`0x13` -> SS = `0x18|3 = 0x1B`, CS = `0x20|3 = 0x23`).
const STAR_VALUE: u64 = (0x0013_u64 << 48) | (0x0008_u64 << 32);

const MAX_PERSONALITIES: usize = 16;

pub type SyscallHandler = fn(&mut TrapFrame);

#[repr(C)]
struct PerCpu {
    kernel_rsp: u64,
    user_rsp: u64,
}

const _: () = assert!(size_of::<PerCpu>() == 16);
const _: () = assert!(offset_of!(PerCpu, kernel_rsp) == 0);
const _: () = assert!(offset_of!(PerCpu, user_rsp) == 8);

struct SyncCell<T>(UnsafeCell<T>);

// SAFETY: `PER_CPU` is accessed only in CPL0 on the active bootstrap CPU with
// interrupts masked during syscall entry and user-mode transitions.
unsafe impl<T> Sync for SyncCell<T> {}

static PER_CPU: SyncCell<PerCpu> = SyncCell(UnsafeCell::new(PerCpu {
    kernel_rsp: 0,
    user_rsp: 0,
}));

static ACTIVE_PERSONALITY: AtomicU8 = AtomicU8::new(0);
static HANDLERS: SpinLock<[Option<SyscallHandler>; MAX_PERSONALITIES]> =
    SpinLock::new([None; MAX_PERSONALITIES]);

unsafe extern "C" {
    fn syscall_entry();
    fn iret_from_trap_frame(frame: *const TrapFrame) -> !;
}

global_asm!(
    r#"
.global syscall_entry
syscall_entry:
    // On entry from Ring 3:
    //   RCX = user RIP, R11 = user RFLAGS, RSP = untrusted user RSP.
    //   IF is cleared by IA32_FMASK.
    swapgs
    mov gs:[8], rsp        // save user RSP into PerCpu.user_rsp
    mov rsp, gs:[0]        // switch to kernel stack (16-byte aligned)

    // Construct TrapFrame (160 bytes = 20 qwords, preserving 16-byte alignment)
    push 0x1B              // ss  = USER_DATA_SELECTOR
    push qword ptr gs:[8]  // rsp = user RSP
    push r11               // rflags
    push 0x23              // cs  = USER_CODE_SELECTOR
    push rcx               // rip

    push rax
    push rbx
    push rcx
    push rdx
    push rsi
    push rdi
    push rbp
    push r8
    push r9
    push r10
    push r11
    push r12
    push r13
    push r14
    push r15

    mov rdi, rsp           // &mut TrapFrame
    call syscall_dispatch

    pop r15
    pop r14
    pop r13
    pop r12
    pop r11
    pop r10
    pop r9
    pop r8
    pop rbp
    pop rdi
    pop rsi
    pop rdx
    add rsp, 8             // skip saved rcx GPR slot (return RIP is in frame.rip)
    pop rbx
    pop rax                // syscall return value

    pop rcx                // frame.rip -> RCX for sysretq
    add rsp, 8             // skip frame.cs
    pop r11                // frame.rflags -> R11 for sysretq
    pop rsp                // frame.rsp -> restore user RSP

    swapgs
    sysretq

.global iret_from_trap_frame
iret_from_trap_frame:
    // rdi = *const TrapFrame (160 bytes: r15..rax, rip, cs, rflags, rsp, ss)
    mov rsp, rdi
    pop r15
    pop r14
    pop r13
    pop r12
    pop r11
    pop r10
    pop r9
    pop r8
    pop rbp
    pop rdi
    pop rsi
    pop rdx
    pop rcx
    pop rbx
    pop rax
    iretq
"#
);

#[inline]
fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    // SAFETY: Reading architectural SYSCALL MSRs is valid in 64-bit CPL0.
    unsafe {
        asm!(
            "rdmsr",
            in("ecx") msr,
            out("eax") low,
            out("edx") high,
            options(nomem, nostack, preserves_flags),
        );
    }
    (u64::from(high) << 32) | u64::from(low)
}

#[inline]
fn wrmsr(msr: u32, value: u64) {
    let low = value as u32;
    let high = (value >> 32) as u32;
    // SAFETY: Writing architectural SYSCALL MSRs is valid in 64-bit CPL0.
    unsafe {
        asm!(
            "wrmsr",
            in("ecx") msr,
            in("eax") low,
            in("edx") high,
            options(nomem, nostack, preserves_flags),
        );
    }
}

/// Initializes `IA32_EFER.SCE`, `IA32_STAR`, `IA32_LSTAR`, `IA32_FMASK`,
/// and binds Ring 0 `IA32_GS_BASE` to `&PER_CPU`.
pub fn init() {
    let efer = rdmsr(IA32_EFER_MSR);
    wrmsr(IA32_EFER_MSR, efer | EFER_SCE_BIT);
    wrmsr(IA32_STAR_MSR, STAR_VALUE);
    wrmsr(IA32_LSTAR_MSR, syscall_entry as *const () as u64);
    wrmsr(IA32_FMASK_MSR, RFLAGS_IF_BIT);
    context::write_gs_base(PER_CPU.0.get() as u64);
    context::write_user_gs_base(0);
}

/// Updates `PerCpu.kernel_rsp` used by `syscall_entry` when entering Ring 0.
pub fn set_kernel_rsp(kernel_rsp: u64) {
    // SAFETY: Called in CPL0 with interrupts masked during context switch.
    unsafe {
        (*PER_CPU.0.get()).kernel_rsp = kernel_rsp;
    }
}

/// Registers a personality's neutral `TrapFrame` syscall handler.
pub fn register_handler(personality_id: u8, handler: SyscallHandler) -> bool {
    let idx = usize::from(personality_id);
    if idx >= MAX_PERSONALITIES {
        return false;
    }
    HANDLERS.lock_irqsave()[idx] = Some(handler);
    true
}

/// Sets the active personality ID used for syscall dispatch on the current CPU.
pub fn set_active_personality(personality_id: u8) {
    ACTIVE_PERSONALITY.store(personality_id, Ordering::Release);
}

#[unsafe(no_mangle)]
extern "C" fn syscall_dispatch(frame: &mut TrapFrame) {
    let id = usize::from(ACTIVE_PERSONALITY.load(Ordering::Acquire));
    let handler = if id < MAX_PERSONALITIES {
        HANDLERS.lock_irqsave()[id]
    } else {
        None
    };

    match handler {
        Some(f) => f(frame),
        None => {
            // Unregistered personality: return neutral sentinel (-38 / ENOSYS-like).
            frame.rax = u64::MAX;
        }
    }
}

/// Enters Ring 3 (`CPL3`) restoring a full `TrapFrame` (used by `fork` child return).
///
/// # Safety
/// `frame` must contain valid Ring 3 `rip`, `rsp`, `cs=0x23`, `ss=0x1B`, and
/// `kernel_stack_top` must be a valid 16-byte-aligned kernel stack top.
pub unsafe fn enter_user_from_trap_frame(
    frame: TrapFrame,
    kernel_stack_top: u64,
    user_gs_base: u64,
) -> ! {
    // SAFETY: We are in CPL0; we place `frame` near the top of the thread's
    // kernel stack so `iret_from_trap_frame` can pop it safely without aliasing.
    unsafe {
        asm!("cli", options(nomem, nostack, preserves_flags));
        (*PER_CPU.0.get()).kernel_rsp = kernel_stack_top;
        (*PER_CPU.0.get()).user_rsp = 0;
        gdt::set_kernel_stack(kernel_stack_top);

        context::write_gs_base(user_gs_base);
        context::write_user_gs_base(PER_CPU.0.get() as u64);

        let frame_dst = (kernel_stack_top - size_of::<TrapFrame>() as u64) as *mut TrapFrame;
        core::ptr::write(frame_dst, frame);
        iret_from_trap_frame(frame_dst);
    }
}

/// Enters Ring 3 (`CPL3`) at `(user_rip, user_rsp)` using `iretq`, configuring
/// `TSS.RSP0` and `PerCpu.kernel_rsp` to `kernel_stack_top`.
///
/// # Safety
/// - `user_rip` and `user_rsp` must be valid, mapped Ring 3 addresses in the active PML4.
/// - `kernel_stack_top` must be a valid, 16-byte-aligned kernel stack top.
pub unsafe fn enter_user_mode(
    user_rip: u64,
    user_rsp: u64,
    kernel_stack_top: u64,
    user_gs_base: u64,
) -> ! {
    // SAFETY: Caller guarantees `kernel_stack_top` is valid and we are in CPL0
    // with exclusive setup for the current CPU's transition to Ring 3.
    unsafe {
        asm!("cli", options(nomem, nostack, preserves_flags));
        (*PER_CPU.0.get()).kernel_rsp = kernel_stack_top;
        (*PER_CPU.0.get()).user_rsp = 0;
        gdt::set_kernel_stack(kernel_stack_top);

        // Set GS_BASE to user's GS (e.g. 0 or TEB) and KERNEL_GS_BASE to &PER_CPU
        // so the first `swapgs` in `syscall_entry` activates `&PER_CPU`.
        context::write_gs_base(user_gs_base);
        context::write_user_gs_base(PER_CPU.0.get() as u64);

        let user_rflags: u64 = 0x202; // IF=1, reserved bit 1=1
        asm!(
            "push {uss}",
            "push {ursp}",
            "push {urflags}",
            "push {ucs}",
            "push {urip}",
            "iretq",
            uss = const USER_DATA_SELECTOR as u64,
            ursp = in(reg) user_rsp,
            urflags = in(reg) user_rflags,
            ucs = const USER_CODE_SELECTOR as u64,
            urip = in(reg) user_rip,
            options(noreturn),
        );
    }
}
