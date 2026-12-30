//! x86_64 SMP multi-core bring-up (Limine MP), per-CPU state, and IPIs.

use core::arch::asm;
use core::hint::spin_loop;
use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use limine::mp::MpInfo;
use limine::request::MpResponse;

use crate::arch::x86_64::{apic, enable_sse, gdt, idt};

pub const MAX_CPUS: usize = 8;
pub const IPI_RESCHEDULE_VECTOR: u8 = 48;
pub const IPI_TLB_SHOOTDOWN_VECTOR: u8 = 49;

const IA32_GS_BASE_MSR: u32 = 0xC000_0101;
const IA32_KERNEL_GS_BASE_MSR: u32 = 0xC000_0102;

/// Per-CPU state block aligned to a cache line.
/// First two qwords match `syscall_entry`'s `gs:[0]` (`kernel_rsp`) and `gs:[8]` (`user_rsp`).
#[repr(C, align(64))]
pub struct CpuLocal {
    pub kernel_rsp: u64,
    pub user_rsp: u64,
    pub cpu_id: u32,
    pub lapic_id: u32,
    pub irq_ticks: AtomicU64,
    pub ipi_resched: AtomicU64,
    pub ipi_tlb: AtomicU64,
    pub online: AtomicBool,
}

impl CpuLocal {
    const fn empty() -> Self {
        Self {
            kernel_rsp: 0,
            user_rsp: 0,
            cpu_id: 0,
            lapic_id: 0,
            irq_ticks: AtomicU64::new(0),
            ipi_resched: AtomicU64::new(0),
            ipi_tlb: AtomicU64::new(0),
            online: AtomicBool::new(false),
        }
    }
}

const _: () = assert!(offset_of!(CpuLocal, kernel_rsp) == 0);
const _: () = assert!(offset_of!(CpuLocal, user_rsp) == 8);
const _: () = assert!(offset_of!(CpuLocal, cpu_id) == 16);
const _: () = assert!(offset_of!(CpuLocal, lapic_id) == 20);
const _: () = assert!(size_of::<CpuLocal>() == 64);

static CPUS: [CpuLocal; MAX_CPUS] = [
    CpuLocal::empty(),
    CpuLocal::empty(),
    CpuLocal::empty(),
    CpuLocal::empty(),
    CpuLocal::empty(),
    CpuLocal::empty(),
    CpuLocal::empty(),
    CpuLocal::empty(),
];

static ONLINE_CPUS: AtomicU32 = AtomicU32::new(1);
static DISCOVERED_CPUS: AtomicU32 = AtomicU32::new(1);
static BSP_LAPIC_ID: AtomicU32 = AtomicU32::new(0);
static AP_TIMER_TICKS_10MS: AtomicU32 = AtomicU32::new(1_000_000);
static KERNEL_CR3: AtomicU64 = AtomicU64::new(0);

static TLB_ACKS: AtomicU32 = AtomicU32::new(0);
static RESCHED_ACKS: AtomicU32 = AtomicU32::new(0);

#[inline]
fn wrmsr(msr: u32, value: u64) {
    let low = value as u32;
    let high = (value >> 32) as u32;
    // SAFETY: Caller invokes `wrmsr` in CPL0 for valid GS base MSRs.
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
fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    // SAFETY: Caller invokes `rdmsr` in CPL0 for valid GS base MSRs.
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

/// Initializes CPU slot 0 (BSP).
pub fn init_bsp(lapic_id: u32, timer_ticks_10ms: u32) {
    BSP_LAPIC_ID.store(lapic_id, Ordering::Release);
    AP_TIMER_TICKS_10MS.store(timer_ticks_10ms, Ordering::Release);

    let cr3: u64;
    // SAFETY: Reading CR3 in CPL0 returns the active kernel PML4 physical address.
    unsafe {
        asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
    }
    KERNEL_CR3.store(cr3, Ordering::Release);

    // SAFETY: `CPUS[0]` is a static `CpuLocal`; writing non-atomic id fields happens
    // once during single-core BSP init before APs start.
    unsafe {
        let ptr = (&CPUS[0] as *const CpuLocal) as *mut CpuLocal;
        (*ptr).cpu_id = 0;
        (*ptr).lapic_id = lapic_id;
    }
    CPUS[0].online.store(true, Ordering::Release);
    ONLINE_CPUS.store(1, Ordering::Release);
    DISCOVERED_CPUS.store(1, Ordering::Release);
}

/// Returns the current logical CPU index (`0` on BSP or if not yet initialized).
#[inline]
pub fn current_cpu_id() -> u32 {
    if ONLINE_CPUS.load(Ordering::Relaxed) <= 1 {
        return 0;
    }
    let lapic = apic::current_lapic_id();
    for (idx, cpu) in CPUS.iter().enumerate() {
        if cpu.online.load(Ordering::Relaxed) && cpu.lapic_id == lapic {
            return idx as u32;
        }
    }
    0
}

#[inline]
pub fn online_cpus() -> u32 {
    ONLINE_CPUS.load(Ordering::Acquire).max(1)
}

#[allow(dead_code)]
#[inline]
pub fn discovered_cpus() -> u32 {
    DISCOVERED_CPUS.load(Ordering::Acquire).max(1)
}

#[inline]
pub fn record_timer_tick() {
    let cid = current_cpu_id() as usize;
    if let Some(cpu) = CPUS.get(cid) {
        cpu.irq_ticks.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub fn record_ipi_resched() {
    let cid = current_cpu_id() as usize;
    if let Some(cpu) = CPUS.get(cid) {
        cpu.ipi_resched.fetch_add(1, Ordering::Relaxed);
    }
    RESCHED_ACKS.fetch_add(1, Ordering::Release);
}

#[inline]
pub fn record_ipi_tlb() {
    // SAFETY: Reloading CR3 flushes non-global TLB entries on the current core.
    unsafe {
        let cr3: u64;
        asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
        asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags));
    }
    let cid = current_cpu_id() as usize;
    if let Some(cpu) = CPUS.get(cid) {
        cpu.ipi_tlb.fetch_add(1, Ordering::Relaxed);
    }
    TLB_ACKS.fetch_add(1, Ordering::Release);
}

/// Returns total timer ticks accumulated across all Application Processors (`cpu_id > 0`).
pub fn ap_timer_ticks() -> u64 {
    let mut sum = 0u64;
    for cpu in CPUS.iter().skip(1) {
        if cpu.online.load(Ordering::Acquire) {
            sum = sum.saturating_add(cpu.irq_ticks.load(Ordering::Relaxed));
        }
    }
    sum
}

/// Entrypoint jumped to by each AP launched via Limine `MpInfo::bootstrap`.
unsafe extern "C" fn ap_entry(info: &MpInfo) -> ! {
    let cpu_id = info.extra_argument() as usize;
    let lapic_id = info.lapic_id;

    let cr3 = KERNEL_CR3.load(Ordering::Acquire);
    if cr3 != 0 {
        // SAFETY: `KERNEL_CR3` holds the valid kernel PML4 physical address set by BSP.
        unsafe {
            asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags));
        }
    }

    enable_sse();
    gdt::init_ap(cpu_id);
    idt::load();

    // SAFETY: Each AP receives a unique `cpu_id` in `1..MAX_CPUS` assigned by BSP.
    let gs_ptr = &CPUS[cpu_id] as *const CpuLocal as u64;
    unsafe {
        let mut_ptr = gs_ptr as *mut CpuLocal;
        (*mut_ptr).cpu_id = cpu_id as u32;
        (*mut_ptr).lapic_id = lapic_id;
    }
    wrmsr(IA32_GS_BASE_MSR, gs_ptr);
    wrmsr(IA32_KERNEL_GS_BASE_MSR, gs_ptr);

    let ticks = AP_TIMER_TICKS_10MS.load(Ordering::Acquire);
    apic::init_ap(ticks);

    CPUS[cpu_id].online.store(true, Ordering::Release);
    ONLINE_CPUS.fetch_add(1, Ordering::Release);

    // SAFETY: Per-AP GDT/TSS/IDT/LAPIC are fully initialized before enabling IRQs.
    unsafe {
        asm!("sti", options(nomem, nostack, preserves_flags));
        loop {
            asm!("hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Bootstraps all Application Processors reported by Limine's `MpResponse`.
pub fn start_aps(resp: &MpResponse) -> (u32, u32) {
    let bsp_lapic = resp.bsp_lapic_id;
    let cpus = resp.cpus();
    let total = cpus.len().min(MAX_CPUS) as u32;
    DISCOVERED_CPUS.store(total, Ordering::Release);

    let mut next_slot = 1usize;
    for cpu_info in cpus.iter() {
        if cpu_info.lapic_id == bsp_lapic {
            continue;
        }
        if next_slot >= MAX_CPUS {
            break;
        }
        cpu_info.bootstrap(ap_entry, next_slot as u64);
        next_slot += 1;
    }

    let expected = next_slot as u32;
    for _ in 0..20_000_000u32 {
        if ONLINE_CPUS.load(Ordering::Acquire) >= expected {
            break;
        }
        spin_loop();
    }
    // Preserve BSP GS base invariant if any diagnostic reads it.
    let _ = rdmsr(IA32_GS_BASE_MSR);
    (ONLINE_CPUS.load(Ordering::Acquire), expected)
}

/// Sends a `TLB_SHOOTDOWN_VECTOR` IPI to every online AP and waits for acknowledgements.
pub fn send_tlb_shootdown_all_aps() -> u32 {
    let expected = online_cpus().saturating_sub(1);
    if expected == 0 {
        return 0;
    }
    let before = TLB_ACKS.load(Ordering::Acquire);
    for cpu in CPUS.iter().skip(1) {
        if cpu.online.load(Ordering::Acquire) {
            apic::send_ipi(cpu.lapic_id, IPI_TLB_SHOOTDOWN_VECTOR);
        }
    }
    for _ in 0..10_000_000u32 {
        if TLB_ACKS.load(Ordering::Acquire).wrapping_sub(before) >= expected {
            break;
        }
        spin_loop();
    }
    TLB_ACKS.load(Ordering::Acquire).wrapping_sub(before)
}

/// Sends a `RESCHEDULE_VECTOR` IPI to every online AP and waits for acknowledgements.
pub fn send_reschedule_all_aps() -> u32 {
    let expected = online_cpus().saturating_sub(1);
    if expected == 0 {
        return 0;
    }
    let before = RESCHED_ACKS.load(Ordering::Acquire);
    for cpu in CPUS.iter().skip(1) {
        if cpu.online.load(Ordering::Acquire) {
            apic::send_ipi(cpu.lapic_id, IPI_RESCHEDULE_VECTOR);
        }
    }
    for _ in 0..10_000_000u32 {
        if RESCHED_ACKS.load(Ordering::Acquire).wrapping_sub(before) >= expected {
            break;
        }
        spin_loop();
    }
    RESCHED_ACKS.load(Ordering::Acquire).wrapping_sub(before)
}
