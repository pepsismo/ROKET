use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::x86_64::apic::{self, SPURIOUS_VECTOR, TIMER_VECTOR};
use crate::arch::x86_64::gdt::{
    DOUBLE_FAULT_IST_INDEX, KERNEL_CODE_SELECTOR, NMI_IST_INDEX,
};
use crate::arch::x86_64::halt_loop;
use crate::drivers::serial;
use crate::qemu;
use crate::sync::spinlock::SpinLock;

const IDT_ENTRIES: usize = 256;
const EXCEPTION_COUNT: usize = 32;

const GATE_INTERRUPT: u8 = 0x8E; // P=1, DPL=0, Type=0xE (64-bit Interrupt Gate)

/// 64-bit IDT gate descriptor (Intel SDM Vol. 3A, Section 6.14.1).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl IdtEntry {
    pub const fn missing() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_mid: 0,
            offset_high: 0,
            reserved: 0,
        }
    }

    pub const fn interrupt_gate(handler: u64, selector: u16, ist: u8) -> Self {
        Self {
            offset_low: (handler & 0xFFFF) as u16,
            selector,
            ist: ist & 0x7,
            type_attr: GATE_INTERRUPT,
            offset_mid: ((handler >> 16) & 0xFFFF) as u16,
            offset_high: ((handler >> 32) & 0xFFFF_FFFF) as u32,
            reserved: 0,
        }
    }
}

/// IDTR operand loaded by `lidt`.
#[repr(C, packed)]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

#[repr(C, align(16))]
struct IdtTable {
    entries: [IdtEntry; IDT_ENTRIES],
}

struct SyncCell<T>(UnsafeCell<T>);

// SAFETY: The IDT is written once during single-core early CPL0 boot before
// interrupts are enabled, then treated as read-only by the CPU.
unsafe impl<T> Sync for SyncCell<T> {}

static IDT: SyncCell<IdtTable> = SyncCell(UnsafeCell::new(IdtTable {
    entries: [IdtEntry::missing(); IDT_ENTRIES],
}));

pub const KEYBOARD_VECTOR: u8 = 33;
pub const MOUSE_VECTOR: u8 = 44;
pub const NET_VECTOR: u8 = 45;

/// Count of `#BP` (vector 3) exceptions handled since boot.
static BREAKPOINT_COUNT: AtomicU64 = AtomicU64::new(0);
/// Count of LAPIC periodic timer ticks (`TIMER_VECTOR` = 32) since boot.
static TIMER_TICKS: AtomicU64 = AtomicU64::new(0);
/// Count of IOAPIC PS/2 keyboard interrupts (`KEYBOARD_VECTOR` = 33) since boot.
static KEYBOARD_IRQS: AtomicU64 = AtomicU64::new(0);
/// Count of IOAPIC PS/2 mouse interrupts (`MOUSE_VECTOR` = 44) since boot.
static MOUSE_IRQS: AtomicU64 = AtomicU64::new(0);
/// Count of APIC spurious interrupts (`SPURIOUS_VECTOR` = 255) since boot.
static SPURIOUS_COUNT: AtomicU64 = AtomicU64::new(0);

/// CPU-pushed interrupt stack frame in 64-bit mode.
#[repr(C)]
pub struct InterruptFrame {
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

/// General-purpose registers saved by `isr_common_stub`.
#[repr(C)]
pub struct SavedRegisters {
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
}

/// Neutral Ring 3 CPU exception descriptor passed to personality fault hooks.
#[derive(Debug, Clone, Copy)]
pub struct UserFaultInfo {
    pub vector: u8,
    pub error_code: u64,
    pub fault_addr: u64,
}

pub type UserFaultHook = fn(UserFaultInfo, &mut InterruptFrame, &mut SavedRegisters);
pub type UserIrqReturnHook = fn(&mut InterruptFrame, &mut SavedRegisters);

const MAX_PERSONALITY_HOOKS: usize = 16;
static USER_FAULT_HOOKS: SpinLock<[Option<UserFaultHook>; MAX_PERSONALITY_HOOKS]> =
    SpinLock::new([None; MAX_PERSONALITY_HOOKS]);
static USER_IRQ_RETURN_HOOKS: SpinLock<[Option<UserIrqReturnHook>; MAX_PERSONALITY_HOOKS]> =
    SpinLock::new([None; MAX_PERSONALITY_HOOKS]);

/// Registers a Ring 3 CPU fault handler for `personality_id`.
pub fn register_user_fault_hook(personality_id: u8, hook: UserFaultHook) {
    let idx = usize::from(personality_id);
    if idx > 0 && idx < MAX_PERSONALITY_HOOKS {
        USER_FAULT_HOOKS.lock_irqsave()[idx] = Some(hook);
    }
}

/// Registers a pre-`iretq` Ring 3 IRQ return hook (used for async signal delivery).
pub fn register_user_irq_return_hook(personality_id: u8, hook: UserIrqReturnHook) {
    let idx = usize::from(personality_id);
    if idx > 0 && idx < MAX_PERSONALITY_HOOKS {
        USER_IRQ_RETURN_HOOKS.lock_irqsave()[idx] = Some(hook);
    }
}

const _: () = assert!(size_of::<IdtEntry>() == 16);
const _: () = assert!(size_of::<DescriptorTablePointer>() == 10);
const _: () = assert!(size_of::<IdtTable>() == IDT_ENTRIES * 16);
const _: () = assert!(size_of::<InterruptFrame>() == 40);
const _: () = assert!(size_of::<SavedRegisters>() == 120);

unsafe extern "C" {
    static isr_stub_table: [u64; EXCEPTION_COUNT];
    fn irq_stub_timer();
    fn irq_stub_keyboard();
    fn irq_stub_mouse();
    fn irq_stub_net();
    fn irq_stub_ipi_resched();
    fn irq_stub_ipi_tlb();
    fn irq_stub_spurious();
}

global_asm!(
    r#"
.macro ISR_NOERR vec
.global isr_stub_\vec
isr_stub_\vec:
    push 0
    push \vec
    jmp isr_common_stub
.endm

.macro ISR_ERR vec
.global isr_stub_\vec
isr_stub_\vec:
    push \vec
    jmp isr_common_stub
.endm

ISR_NOERR 0
ISR_NOERR 1
ISR_NOERR 2
ISR_NOERR 3
ISR_NOERR 4
ISR_NOERR 5
ISR_NOERR 6
ISR_NOERR 7
ISR_ERR   8
ISR_NOERR 9
ISR_ERR   10
ISR_ERR   11
ISR_ERR   12
ISR_ERR   13
ISR_ERR   14
ISR_NOERR 15
ISR_NOERR 16
ISR_ERR   17
ISR_NOERR 18
ISR_NOERR 19
ISR_NOERR 20
ISR_ERR   21
ISR_NOERR 22
ISR_NOERR 23
ISR_NOERR 24
ISR_NOERR 25
ISR_NOERR 26
ISR_NOERR 27
ISR_NOERR 28
ISR_ERR   29
ISR_ERR   30
ISR_NOERR 31

.global isr_common_stub
isr_common_stub:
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

    // If the exception originated in Ring 3 (CS & 3 != 0), swap GS_BASE to
    // kernel PerCpu before running Rust CPL0 code, and restore user GS_BASE
    // (e.g. Windows TEB) before returning via iretq.
    // Stack: 15 GPRs (120 B) + vec (8 B) + err (8 B) + rip (8 B) => CS at [rsp + 144].
    test qword ptr [rsp + 144], 3
    jz 1f
    swapgs
1:
    mov rdi, [rsp + 120]   // vector
    mov rsi, [rsp + 128]   // error_code
    lea rdx, [rsp + 136]   // &InterruptFrame
    mov rcx, rsp           // &SavedRegisters
    call exception_dispatch

    test qword ptr [rsp + 144], 3
    jz 2f
    swapgs
2:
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
    add rsp, 16            // drop vector and error_code
    iretq

.global irq_stub_timer
irq_stub_timer:
    push 0
    push 32
    jmp irq_common_stub

.global irq_stub_keyboard
irq_stub_keyboard:
    push 0
    push 33
    jmp irq_common_stub

.global irq_stub_mouse
irq_stub_mouse:
    push 0
    push 44
    jmp irq_common_stub

.global irq_stub_net
irq_stub_net:
    push 0
    push 45
    jmp irq_common_stub

.global irq_stub_ipi_resched
irq_stub_ipi_resched:
    push 0
    push 48
    jmp irq_common_stub

.global irq_stub_ipi_tlb
irq_stub_ipi_tlb:
    push 0
    push 49
    jmp irq_common_stub

.global irq_stub_spurious
irq_stub_spurious:
    push 0
    push 255
    jmp irq_common_stub

.global irq_common_stub
irq_common_stub:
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

    // If interrupted from Ring 3 (CS & 3 != 0), swap GS_BASE to kernel PerCpu.
    // Stack: 15 GPRs (120 B) + vec (8 B) + err (8 B) + rip (8 B) => CS at [rsp + 144].
    test qword ptr [rsp + 144], 3
    jz 1f
    swapgs
1:
    mov rdi, [rsp + 120]   // vector
    mov rsi, [rsp + 144]   // cs
    and rsi, 3             // cpl (3 if Ring 3)
    lea rdx, [rsp + 136]   // &mut InterruptFrame
    mov rcx, rsp           // &mut SavedRegisters
    call irq_dispatch

    test qword ptr [rsp + 144], 3
    jz 2f
    swapgs
2:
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
    add rsp, 16            // drop vector and dummy error_code
    iretq

.section .rodata
.global isr_stub_table
.align 8
isr_stub_table:
    .quad isr_stub_0
    .quad isr_stub_1
    .quad isr_stub_2
    .quad isr_stub_3
    .quad isr_stub_4
    .quad isr_stub_5
    .quad isr_stub_6
    .quad isr_stub_7
    .quad isr_stub_8
    .quad isr_stub_9
    .quad isr_stub_10
    .quad isr_stub_11
    .quad isr_stub_12
    .quad isr_stub_13
    .quad isr_stub_14
    .quad isr_stub_15
    .quad isr_stub_16
    .quad isr_stub_17
    .quad isr_stub_18
    .quad isr_stub_19
    .quad isr_stub_20
    .quad isr_stub_21
    .quad isr_stub_22
    .quad isr_stub_23
    .quad isr_stub_24
    .quad isr_stub_25
    .quad isr_stub_26
    .quad isr_stub_27
    .quad isr_stub_28
    .quad isr_stub_29
    .quad isr_stub_30
    .quad isr_stub_31
"#
);

fn exception_name(vector: u64) -> &'static str {
    match vector {
        0 => "#DE Divide Error",
        1 => "#DB Debug",
        2 => "#NMI Non-Maskable Interrupt",
        3 => "#BP Breakpoint",
        4 => "#OF Overflow",
        5 => "#BR BOUND Range Exceeded",
        6 => "#UD Invalid Opcode",
        7 => "#NM Device Not Available",
        8 => "#DF Double Fault",
        9 => "Coprocessor Segment Overrun",
        10 => "#TS Invalid TSS",
        11 => "#NP Segment Not Present",
        12 => "#SS Stack-Segment Fault",
        13 => "#GP General Protection Fault",
        14 => "#PF Page Fault",
        16 => "#MF x87 Floating-Point Exception",
        17 => "#AC Alignment Check",
        18 => "#MC Machine Check",
        19 => "#XM SIMD Floating-Point Exception",
        20 => "#VE Virtualization Exception",
        21 => "#CP Control Protection Exception",
        28 => "#HV Hypervisor Injection Exception",
        29 => "#VC VMM Communication Exception",
        30 => "#SX Security Exception",
        _ => "Reserved Exception",
    }
}

#[inline]
fn read_cr2() -> u64 {
    let val: u64;
    // SAFETY: Reading CR2 is valid in CPL0 and reports the faulting linear address.
    unsafe {
        asm!("mov {}, cr2", out(reg) val, options(nomem, nostack, preserves_flags));
    }
    val
}

#[inline]
fn read_cr3() -> u64 {
    let val: u64;
    // SAFETY: Reading CR3 is valid in CPL0 and reports the active PML4 physical address.
    unsafe {
        asm!("mov {}, cr3", out(reg) val, options(nomem, nostack, preserves_flags));
    }
    val
}

/// Central x86_64 exception dispatcher called from `isr_common_stub`.
///
/// Must never panic, allocate, or acquire non-IRQ-safe locks.
#[unsafe(no_mangle)]
extern "C" fn exception_dispatch(
    vector: u64,
    error_code: u64,
    frame: &mut InterruptFrame,
    regs: &mut SavedRegisters,
) {
    // Recoverable self-test exception: `#BP` (vector 3).
    if vector == 3 {
        BREAKPOINT_COUNT.fetch_add(1, Ordering::Relaxed);
        return;
    }

    // Recoverable Ring 3 demand-zero `#PF` (vector 14):
    // Require CPL3 (`CS & 3 == 3`) and error_code bits:
    //   P=0 (bit 0: non-present), U=1 (bit 2: user access),
    //   R=0 (bit 3: no reserved bit), I=0 (bit 4: data access, not insn fetch).
    if vector == 14 && (frame.cs & 3) == 3 && (error_code & 0b11101) == 0b00100 {
        let cr2 = read_cr2();
        let is_write = (error_code & (1 << 1)) != 0;
        if crate::mm::try_fault_in_user_page(crate::mm::VirtAddr(cr2), is_write).is_ok() {
            return;
        }
    }

    // Recoverable Ring 3 Copy-on-Write (`PageFlags::COW`) `#PF` (vector 14):
    //   P=1 (present), W=1 (write), U=1 (user), R=0, I=0 (`0b00111`).
    if vector == 14 && (frame.cs & 3) == 3 && (error_code & 0b11111) == 0b00111 {
        let cr2 = read_cr2();
        if crate::mm::paging::resolve_cow_fault(crate::mm::VirtAddr(cr2)).is_ok() {
            return;
        }
    }

    // Ring 3 Fault Isolation (`CPL3`): never crash the kernel when a user process faults!
    // Dispatch to the active personality's `UserFaultHook` (which either pushes a Ring 3
    // signal/exception frame and returns, or terminates only the faulting user process).
    if (frame.cs & 3) == 3 {
        let fault_addr = if vector == 14 { read_cr2() } else { frame.rip };
        let pid_opt = crate::task::current_process().map(|p| (p.pid.0, p.personality_id().0));
        if let Some((_pid, pers)) = pid_opt {
            let hook_opt = USER_FAULT_HOOKS
                .lock_irqsave()
                .get(usize::from(pers))
                .copied()
                .flatten();
            if let Some(hook) = hook_opt {
                hook(
                    UserFaultInfo {
                        vector: vector as u8,
                        error_code,
                        fault_addr,
                    },
                    frame,
                    regs,
                );
                return;
            }
        }
        serial::panic_print(core::format_args!(
            "[USER-FAULT] vec={} ({}) RIP={:#018x} addr={:#018x} err={:#x} -> process terminated\n",
            vector,
            exception_name(vector),
            frame.rip,
            fault_addr,
            error_code
        ));
        crate::task::exit_current_process_signaled(11, -11);
    }

    let name = exception_name(vector);
    let cr3 = read_cr3();

    serial::panic_print(core::format_args!(
        "\n[EXCEPTION] vec={} ({}) err={:#x}\n\
         [EXCEPTION] RIP={:#018x} CS={:#x} RFLAGS={:#018x}\n\
         [EXCEPTION] RSP={:#018x} SS={:#x} CR3={:#018x}\n\
         [EXCEPTION] RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}\n",
        vector,
        name,
        error_code,
        frame.rip,
        frame.cs,
        frame.rflags,
        frame.rsp,
        frame.ss,
        cr3,
        regs.rax,
        regs.rbx,
        regs.rcx,
        regs.rdx,
    ));

    if vector == 14 {
        let cr2 = read_cr2();
        let present = if (error_code & (1 << 0)) != 0 { 1 } else { 0 };
        let write = if (error_code & (1 << 1)) != 0 { 1 } else { 0 };
        let user = if (error_code & (1 << 2)) != 0 { 1 } else { 0 };
        let reserved = if (error_code & (1 << 3)) != 0 { 1 } else { 0 };
        let instr_fetch = if (error_code & (1 << 4)) != 0 { 1 } else { 0 };
        serial::panic_print(core::format_args!(
            "[EXCEPTION] #PF CR2={:#018x} [P={} W={} U={} R={} I={}]\n",
            cr2, present, write, user, reserved, instr_fetch
        ));
    }

    qemu::exit(qemu::QemuExitCode::Failure);
    halt_loop();
}

/// Hardware IRQ dispatcher called from `irq_common_stub`.
///
/// Must never panic, allocate, or acquire non-IRQ-safe locks.
#[unsafe(no_mangle)]
extern "C" fn irq_dispatch(
    vector: u64,
    cpl: u64,
    frame: &mut InterruptFrame,
    regs: &mut SavedRegisters,
) {
    if vector == u64::from(TIMER_VECTOR) {
        crate::arch::x86_64::smp::record_timer_tick();
        if crate::arch::x86_64::smp::current_cpu_id() == 0 {
            TIMER_TICKS.fetch_add(1, Ordering::Relaxed);
            apic::eoi();
            if cpl == 3 {
                crate::task::on_timer_tick_from_user();
                deliver_irq_return_hook(frame, regs);
            }
        } else {
            apic::eoi();
        }
        return;
    }

    if vector == u64::from(KEYBOARD_VECTOR) {
        KEYBOARD_IRQS.fetch_add(1, Ordering::Relaxed);
        crate::drivers::keyboard::on_irq();
        apic::eoi();
        if cpl == 3 {
            deliver_irq_return_hook(frame, regs);
        }
        return;
    }

    if vector == u64::from(MOUSE_VECTOR) {
        MOUSE_IRQS.fetch_add(1, Ordering::Relaxed);
        crate::drivers::mouse::on_irq();
        apic::eoi();
        if cpl == 3 {
            deliver_irq_return_hook(frame, regs);
        }
        return;
    }

    if vector == u64::from(NET_VECTOR) {
        crate::drivers::virtio_net::on_irq();
        apic::eoi();
        return;
    }

    if vector == u64::from(crate::arch::x86_64::smp::IPI_RESCHEDULE_VECTOR) {
        crate::arch::x86_64::smp::record_ipi_resched();
        apic::eoi();
        return;
    }

    if vector == u64::from(crate::arch::x86_64::smp::IPI_TLB_SHOOTDOWN_VECTOR) {
        crate::arch::x86_64::smp::record_ipi_tlb();
        apic::eoi();
        return;
    }

    if vector == u64::from(SPURIOUS_VECTOR) {
        // Intel SDM: do NOT send EOI for APIC spurious interrupts.
        SPURIOUS_COUNT.fetch_add(1, Ordering::Relaxed);
        return;
    }

    apic::eoi();
}

#[inline]
fn deliver_irq_return_hook(frame: &mut InterruptFrame, regs: &mut SavedRegisters) {
    if (frame.cs & 3) != 3 {
        return;
    }
    if let Some(proc) = crate::task::current_process() {
        let pers = usize::from(proc.personality_id().0);
        let hook_opt = USER_IRQ_RETURN_HOOKS
            .lock_irqsave()
            .get(pers)
            .copied()
            .flatten();
        if let Some(hook) = hook_opt {
            hook(frame, regs);
        }
    }
}

/// Initializes the IDT with handlers for CPU exceptions `0..32` and hardware
/// IRQs (LAPIC timer vector 32, spurious vector 255), then executes `lidt`.
pub fn init() {
    // SAFETY: Reading the linker-provided static stub table and initializing the
    // IDT during single-core early CPL0 boot before interrupts are enabled.
    let idtr = unsafe {
        let idt = &mut *IDT.0.get();
        let mut i = 0;
        while i < EXCEPTION_COUNT {
            let ist = match i {
                2 => NMI_IST_INDEX,
                8 => DOUBLE_FAULT_IST_INDEX,
                _ => 0,
            };
            idt.entries[i] = IdtEntry::interrupt_gate(isr_stub_table[i], KERNEL_CODE_SELECTOR, ist);
            i += 1;
        }

        idt.entries[usize::from(TIMER_VECTOR)] =
            IdtEntry::interrupt_gate(irq_stub_timer as *const () as u64, KERNEL_CODE_SELECTOR, 0);
        idt.entries[usize::from(KEYBOARD_VECTOR)] = IdtEntry::interrupt_gate(
            irq_stub_keyboard as *const () as u64,
            KERNEL_CODE_SELECTOR,
            0,
        );
        idt.entries[usize::from(MOUSE_VECTOR)] = IdtEntry::interrupt_gate(
            irq_stub_mouse as *const () as u64,
            KERNEL_CODE_SELECTOR,
            0,
        );
        idt.entries[usize::from(NET_VECTOR)] = IdtEntry::interrupt_gate(
            irq_stub_net as *const () as u64,
            KERNEL_CODE_SELECTOR,
            0,
        );
        idt.entries[usize::from(crate::arch::x86_64::smp::IPI_RESCHEDULE_VECTOR)] =
            IdtEntry::interrupt_gate(
                irq_stub_ipi_resched as *const () as u64,
                KERNEL_CODE_SELECTOR,
                0,
            );
        idt.entries[usize::from(crate::arch::x86_64::smp::IPI_TLB_SHOOTDOWN_VECTOR)] =
            IdtEntry::interrupt_gate(
                irq_stub_ipi_tlb as *const () as u64,
                KERNEL_CODE_SELECTOR,
                0,
            );
        idt.entries[usize::from(SPURIOUS_VECTOR)] = IdtEntry::interrupt_gate(
            irq_stub_spurious as *const () as u64,
            KERNEL_CODE_SELECTOR,
            0,
        );

        DescriptorTablePointer {
            limit: (size_of::<IdtTable>() - 1) as u16,
            base: idt.entries.as_ptr() as u64,
        }
    };

    // SAFETY: `idtr` references a valid, aligned 256-entry static IDT with
    // handlers for exceptions `0..32` pointing to valid CPL0 code.
    unsafe {
        asm!("lidt [{}]", in(reg) &idtr, options(readonly, nostack, preserves_flags));
    }
}

/// Loads the already-initialized shared IDT onto an Application Processor (AP).
pub fn load() {
    // SAFETY: `IDT` is fully populated by BSP before APs are started and treated as read-only.
    let idtr = unsafe {
        let idt = &*IDT.0.get();
        DescriptorTablePointer {
            limit: (size_of::<IdtTable>() - 1) as u16,
            base: idt.entries.as_ptr() as u64,
        }
    };
    // SAFETY: Loading the shared read-only IDT in CPL0 on an AP is safe.
    unsafe {
        asm!("lidt [{}]", in(reg) &idtr, options(readonly, nostack, preserves_flags));
    }
}

/// Triggers a `#BP` (int3) software breakpoint and returns the updated handler count.
pub fn breakpoint_count() -> u64 {
    BREAKPOINT_COUNT.load(Ordering::Relaxed)
}

pub fn trigger_breakpoint() {
    // SAFETY: `#BP` (vector 3) is installed in the IDT before this call and
    // returns cleanly via `iretq` after incrementing `BREAKPOINT_COUNT`.
    unsafe {
        asm!("int3", options(nomem, nostack, preserves_flags));
    }
}

/// Returns the number of LAPIC timer ticks received so far.
pub fn timer_ticks() -> u64 {
    TIMER_TICKS.load(Ordering::Relaxed)
}

/// Returns the number of APIC spurious interrupts received so far.
pub fn spurious_count() -> u64 {
    SPURIOUS_COUNT.load(Ordering::Relaxed)
}

/// Returns the number of IOAPIC PS/2 keyboard IRQs received so far.
#[allow(dead_code)]
pub fn keyboard_irqs() -> u64 {
    KEYBOARD_IRQS.load(Ordering::Relaxed)
}
