use core::arch::{asm, global_asm};
use core::mem::{align_of, offset_of, size_of};

const IA32_FS_BASE_MSR: u32 = 0xC000_0100;
const IA32_GS_BASE_MSR: u32 = 0xC000_0101;
const IA32_KERNEL_GS_BASE_MSR: u32 = 0xC000_0102;

/// Callee-saved kernel CPU context swapped by `switch_context`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct CpuContext {
    pub rbx: u64,
    pub rbp: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rsp: u64,
}

/// 512-byte, 16-byte-aligned x86_64 `FXSAVE`/`FXRSTOR` state area (x87 + SSE).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct FxSaveArea {
    pub data: [u8; 512],
}

impl FxSaveArea {
    /// Returns a clean initial x87/SSE state (`FCW = 0x037F`, `MXCSR = 0x1F80`).
    pub const fn new_clean() -> Self {
        let mut data = [0u8; 512];
        // FCW at offset 0x00 = 0x037F (all x87 exceptions masked, 64-bit precision)
        data[0] = 0x7F;
        data[1] = 0x03;
        // MXCSR at offset 0x18 = 0x1F80 (all SSE exceptions masked)
        data[0x18] = 0x80;
        data[0x19] = 0x1F;
        Self { data }
    }
}

impl Default for FxSaveArea {
    fn default() -> Self {
        Self::new_clean()
    }
}

const _: () = assert!(size_of::<FxSaveArea>() == 512);
const _: () = assert!(align_of::<FxSaveArea>() == 16);

/// Architecture-specific state saved per thread.
///
/// Both `user_fs_base` and `user_gs_base` are stored neutrally so Linux (TLS via
/// `FS_BASE`), Windows (TEB via `GS_BASE`), and macOS (TSD via `GS_BASE`) share
/// the same scheduler without ABI-specific branches in `kernel/`.
#[derive(Default, Clone, Copy)]
pub struct ThreadArchState {
    pub kernel_ctx: CpuContext,
    pub kernel_stack_top: u64,
    pub user_fs_base: u64,
    pub user_gs_base: u64,
    pub fpu: FxSaveArea,
}

/// Neutral user/kernel trap frame saved at syscall or exception boundaries.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
#[allow(dead_code)]
pub struct TrapFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

const _: () = assert!(size_of::<CpuContext>() == 56);
const _: () = assert!(offset_of!(CpuContext, rbx) == 0);
const _: () = assert!(offset_of!(CpuContext, rbp) == 8);
const _: () = assert!(offset_of!(CpuContext, r12) == 16);
const _: () = assert!(offset_of!(CpuContext, r13) == 24);
const _: () = assert!(offset_of!(CpuContext, r14) == 32);
const _: () = assert!(offset_of!(CpuContext, r15) == 40);
const _: () = assert!(offset_of!(CpuContext, rsp) == 48);
const _: () = assert!(size_of::<TrapFrame>() == 160);

unsafe extern "C" {
    /// Saves callee-saved registers and `RSP` into `*old`, loads them from `*new`,
    /// and returns onto `*new`'s stack.
    pub fn switch_context(old: *mut CpuContext, new: *const CpuContext);
}

global_asm!(
    r#"
.global switch_context
switch_context:
    // rdi = *mut CpuContext (old), rsi = *const CpuContext (new)
    mov [rdi + 0],  rbx
    mov [rdi + 8],  rbp
    mov [rdi + 16], r12
    mov [rdi + 24], r13
    mov [rdi + 32], r14
    mov [rdi + 40], r15
    mov [rdi + 48], rsp

    mov rbx, [rsi + 0]
    mov rbp, [rsi + 8]
    mov r12, [rsi + 16]
    mov r13, [rsi + 24]
    mov r14, [rsi + 32]
    mov r15, [rsi + 40]
    mov rsp, [rsi + 48]
    ret
"#
);

#[inline]
fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    // SAFETY: Reading architectural FS/GS base MSRs is valid in 64-bit CPL0.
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
    // SAFETY: Writing canonical addresses to FS/GS base MSRs is valid in CPL0.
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

#[inline]
#[allow(dead_code)]
pub fn read_fs_base() -> u64 {
    rdmsr(IA32_FS_BASE_MSR)
}

#[inline]
pub fn write_fs_base(addr: u64) {
    wrmsr(IA32_FS_BASE_MSR, addr);
}

#[inline]
#[allow(dead_code)]
pub fn read_gs_base() -> u64 {
    rdmsr(IA32_GS_BASE_MSR)
}

#[inline]
#[allow(dead_code)]
pub fn write_gs_base(addr: u64) {
    wrmsr(IA32_GS_BASE_MSR, addr);
}

#[inline]
#[allow(dead_code)]
pub fn read_kernel_gs_base() -> u64 {
    rdmsr(IA32_KERNEL_GS_BASE_MSR)
}

/// Saves x87/SSE state into a 16-byte-aligned `FxSaveArea`.
///
/// # Safety
/// `area` must be valid, writable, and 16-byte aligned; SSE/FXSR must be enabled.
#[inline]
pub unsafe fn fxsave(area: *mut FxSaveArea) {
    // SAFETY: Caller guarantees `area` is 16-byte aligned and writable in CPL0.
    unsafe {
        asm!("fxsave64 [{}]", in(reg) area, options(nostack, preserves_flags));
    }
}

/// Restores x87/SSE state from a 16-byte-aligned `FxSaveArea`.
///
/// # Safety
/// `area` must be valid, readable, and 16-byte aligned; SSE/FXSR must be enabled.
#[inline]
pub unsafe fn fxrstor(area: *const FxSaveArea) {
    // SAFETY: Caller guarantees `area` is 16-byte aligned and readable in CPL0.
    unsafe {
        asm!("fxrstor64 [{}]", in(reg) area, options(nostack, preserves_flags));
    }
}

/// Writes `IA32_KERNEL_GS_BASE`, which becomes the user-space `GS_BASE` after `swapgs`.
#[inline]
pub fn write_user_gs_base(addr: u64) {
    wrmsr(IA32_KERNEL_GS_BASE_MSR, addr);
}
