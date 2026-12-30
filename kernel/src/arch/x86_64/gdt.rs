use core::arch::asm;
use core::cell::UnsafeCell;
use core::mem::{offset_of, size_of};
use core::ptr;

pub const KERNEL_CODE_SELECTOR: u16 = 0x08;
pub const KERNEL_DATA_SELECTOR: u16 = 0x10;
#[allow(dead_code)]
pub const USER_DATA_SELECTOR: u16 = 0x18 | 3;
#[allow(dead_code)]
pub const USER_CODE_SELECTOR: u16 = 0x20 | 3;
pub const TSS_SELECTOR: u16 = 0x28;

/// IST index (1-based in IDT entries) for Double Fault (`#DF`, vector 8).
pub const DOUBLE_FAULT_IST_INDEX: u8 = 1;
/// IST index (1-based in IDT entries) for Non-Maskable Interrupt (`#NMI`, vector 2).
pub const NMI_IST_INDEX: u8 = 2;

const IST_STACK_SIZE: usize = 4096 * 4; // 16 KiB per dedicated exception stack

/// 64-bit Task State Segment (Intel SDM Vol. 3A, Section 8.7).
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct Tss64 {
    reserved1: u32,
    rsp: [u64; 3],
    reserved2: u64,
    ist: [u64; 7],
    reserved3: u64,
    reserved4: u16,
    iomap_base: u16,
}

impl Tss64 {
    pub const fn new() -> Self {
        Self {
            reserved1: 0,
            rsp: [0; 3],
            reserved2: 0,
            ist: [0; 7],
            reserved3: 0,
            reserved4: 0,
            iomap_base: size_of::<Self>() as u16,
        }
    }
}

/// GDTR operand loaded by `lgdt`.
#[repr(C, packed)]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

/// GDT ordered for `SYSCALL`/`SYSRET` compatibility:
/// - 0x00: Null
/// - 0x08: Kernel Code 64-bit (DPL=0)
/// - 0x10: Kernel Data (DPL=0)
/// - 0x18: User Data (DPL=3)
/// - 0x20: User Code 64-bit (DPL=3)
/// - 0x28..0x38: 64-bit TSS (16 bytes, 2 slots)
#[repr(C, align(16))]
struct GdtTable {
    entries: [u64; 7],
}

#[repr(C, align(16))]
struct AlignedStack([u8; IST_STACK_SIZE]);

struct SyncCell<T>(UnsafeCell<T>);

// SAFETY: Access to the boot-time GDT, TSS, and IST stacks is strictly serialized
// during single-core early initialization (`gdt::init`) before interrupts or APs start.
unsafe impl<T> Sync for SyncCell<T> {}

static TSS: SyncCell<Tss64> = SyncCell(UnsafeCell::new(Tss64::new()));
static DOUBLE_FAULT_STACK: SyncCell<AlignedStack> =
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE])));
static NMI_STACK: SyncCell<AlignedStack> =
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE])));

static GDT: SyncCell<GdtTable> = SyncCell(UnsafeCell::new(GdtTable {
    entries: [
        0x0000_0000_0000_0000, // 0x00: Null
        0x00AF_9A00_0000_FFFF, // 0x08: Kernel Code 64-bit (P=1, DPL=0, L=1, RX)
        0x00CF_9200_0000_FFFF, // 0x10: Kernel Data (P=1, DPL=0, RW)
        0x00CF_F200_0000_FFFF, // 0x18: User Data (P=1, DPL=3, RW)
        0x00AF_FA00_0000_FFFF, // 0x20: User Code 64-bit (P=1, DPL=3, L=1, RX)
        0x0000_0000_0000_0000, // 0x28: TSS low (filled at init)
        0x0000_0000_0000_0000, // 0x30: TSS high (filled at init)
    ],
}));

const _: () = assert!(size_of::<Tss64>() == 104);
const _: () = assert!(offset_of!(Tss64, rsp) == 4);
const _: () = assert!(offset_of!(Tss64, ist) == 36);
const _: () = assert!(offset_of!(Tss64, iomap_base) == 102);
const _: () = assert!(size_of::<DescriptorTablePointer>() == 10);
const _: () = assert!(size_of::<GdtTable>() == 64); // 7 * 8 = 56, aligned to 16 = 64

fn stack_top(stack: &SyncCell<AlignedStack>) -> u64 {
    let base = stack.0.get() as usize;
    let top = base + IST_STACK_SIZE;
    // Ensure 16-byte stack alignment required by x86_64 ABI on exception entry.
    (top & !0xF) as u64
}

fn encode_tss_descriptor(base: u64, limit: u32) -> (u64, u64) {
    let limit = u64::from(limit);
    let low = (limit & 0xFFFF)
        | ((base & 0x00FF_FFFF) << 16)
        | (0x89u64 << 40) // P=1, DPL=0, S=0, Type=64-bit TSS (Available)
        | (((limit >> 16) & 0x0F) << 48)
        | (((base >> 24) & 0xFF) << 56);
    let high = base >> 32;
    (low, high)
}

/// Initializes the GDT, configures the 64-bit TSS with dedicated IST stacks
/// for `#DF` and `#NMI`, loads segment registers, and activates the TSS.
pub fn init() {
    let df_top = stack_top(&DOUBLE_FAULT_STACK);
    let nmi_top = stack_top(&NMI_STACK);

    // SAFETY: Called once during early single-core CPL0 boot before interrupts
    // are enabled, so exclusive access to `TSS` and `GDT` is guaranteed.
    let (tss_base, tss_limit) = unsafe {
        let tss_ptr = TSS.0.get();
        let ist_ptr = ptr::addr_of_mut!((*tss_ptr).ist) as *mut u64;
        ptr::write_unaligned(ist_ptr.add((DOUBLE_FAULT_IST_INDEX - 1) as usize), df_top);
        ptr::write_unaligned(ist_ptr.add((NMI_IST_INDEX - 1) as usize), nmi_top);
        (tss_ptr as u64, (size_of::<Tss64>() - 1) as u32)
    };

    let (tss_low, tss_high) = encode_tss_descriptor(tss_base, tss_limit);

    // SAFETY: Exclusive access during single-core early CPL0 boot.
    let gdtr = unsafe {
        let gdt = &mut *GDT.0.get();
        gdt.entries[5] = tss_low;
        gdt.entries[6] = tss_high;
        DescriptorTablePointer {
            limit: (7 * size_of::<u64>() - 1) as u16,
            base: gdt.entries.as_ptr() as u64,
        }
    };

    // SAFETY: `gdtr` points to a valid static GDT with kernel code (0x08),
    // kernel data (0x10), and 64-bit TSS (0x28). Reloading CS via far return,
    // data segment selectors, and TR is valid in CPL0.
    unsafe {
        asm!(
            "lgdt [{gdtr}]",
            "push {kcode}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            "retfq",
            "2:",
            "mov ax, {kdata}",
            "mov ds, ax",
            "mov es, ax",
            "mov fs, ax",
            "mov gs, ax",
            "mov ss, ax",
            "ltr {tss:x}",
            gdtr = in(reg) &gdtr,
            kcode = const KERNEL_CODE_SELECTOR as u64,
            kdata = const KERNEL_DATA_SELECTOR,
            tss = in(reg) TSS_SELECTOR,
            tmp = lateout(reg) _,
            out("rax") _,
        );
    }
}

/// Updates `TSS.RSP0` for the kernel stack of the currently running thread.
#[allow(dead_code)]
pub fn set_kernel_stack(rsp0: u64) {
    // SAFETY: Caller runs in CPL0 with serialized access to the active CPU's TSS.
    unsafe {
        let rsp_ptr = ptr::addr_of_mut!((*TSS.0.get()).rsp) as *mut u64;
        ptr::write_unaligned(rsp_ptr, rsp0);
    }
}

const AP_MAX_SLOTS: usize = 8;
static AP_TSS: [SyncCell<Tss64>; AP_MAX_SLOTS] = [
    SyncCell(UnsafeCell::new(Tss64::new())),
    SyncCell(UnsafeCell::new(Tss64::new())),
    SyncCell(UnsafeCell::new(Tss64::new())),
    SyncCell(UnsafeCell::new(Tss64::new())),
    SyncCell(UnsafeCell::new(Tss64::new())),
    SyncCell(UnsafeCell::new(Tss64::new())),
    SyncCell(UnsafeCell::new(Tss64::new())),
    SyncCell(UnsafeCell::new(Tss64::new())),
];
static AP_DF_STACKS: [SyncCell<AlignedStack>; AP_MAX_SLOTS] = [
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
];
static AP_NMI_STACKS: [SyncCell<AlignedStack>; AP_MAX_SLOTS] = [
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
    SyncCell(UnsafeCell::new(AlignedStack([0; IST_STACK_SIZE]))),
];
const fn base_gdt() -> GdtTable {
    GdtTable {
        entries: [
            0x0000_0000_0000_0000,
            0x00AF_9A00_0000_FFFF,
            0x00CF_9200_0000_FFFF,
            0x00CF_F200_0000_FFFF,
            0x00AF_FA00_0000_FFFF,
            0x0000_0000_0000_0000,
            0x0000_0000_0000_0000,
        ],
    }
}
static AP_GDTS: [SyncCell<GdtTable>; AP_MAX_SLOTS] = [
    SyncCell(UnsafeCell::new(base_gdt())),
    SyncCell(UnsafeCell::new(base_gdt())),
    SyncCell(UnsafeCell::new(base_gdt())),
    SyncCell(UnsafeCell::new(base_gdt())),
    SyncCell(UnsafeCell::new(base_gdt())),
    SyncCell(UnsafeCell::new(base_gdt())),
    SyncCell(UnsafeCell::new(base_gdt())),
    SyncCell(UnsafeCell::new(base_gdt())),
];

/// Initializes a dedicated GDT, TSS, and IST stacks for Application Processor `cpu_id`.
pub fn init_ap(cpu_id: usize) {
    let slot = cpu_id.min(AP_MAX_SLOTS - 1);
    let df_top = stack_top(&AP_DF_STACKS[slot]);
    let nmi_top = stack_top(&AP_NMI_STACKS[slot]);

    // SAFETY: Each AP invokes `init_ap` with its own unique `cpu_id` slot.
    let (tss_base, tss_limit) = unsafe {
        let tss_ptr = AP_TSS[slot].0.get();
        let ist_ptr = ptr::addr_of_mut!((*tss_ptr).ist) as *mut u64;
        ptr::write_unaligned(ist_ptr.add((DOUBLE_FAULT_IST_INDEX - 1) as usize), df_top);
        ptr::write_unaligned(ist_ptr.add((NMI_IST_INDEX - 1) as usize), nmi_top);
        (tss_ptr as u64, (size_of::<Tss64>() - 1) as u32)
    };
    let (tss_low, tss_high) = encode_tss_descriptor(tss_base, tss_limit);

    // SAFETY: Exclusive access to `AP_GDTS[slot]` for this AP.
    let gdtr = unsafe {
        let gdt = &mut *AP_GDTS[slot].0.get();
        gdt.entries[5] = tss_low;
        gdt.entries[6] = tss_high;
        DescriptorTablePointer {
            limit: (7 * size_of::<u64>() - 1) as u16,
            base: gdt.entries.as_ptr() as u64,
        }
    };

    // SAFETY: Reloading segment selectors and TR with this AP's valid GDT/TSS in CPL0.
    unsafe {
        asm!(
            "lgdt [{gdtr}]",
            "push {kcode}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            "retfq",
            "2:",
            "mov ax, {kdata}",
            "mov ds, ax",
            "mov es, ax",
            "mov fs, ax",
            "mov gs, ax",
            "mov ss, ax",
            "ltr {tss:x}",
            gdtr = in(reg) &gdtr,
            kcode = const KERNEL_CODE_SELECTOR as u64,
            kdata = const KERNEL_DATA_SELECTOR,
            tss = in(reg) TSS_SELECTOR,
            tmp = lateout(reg) _,
            out("rax") _,
        );
    }
}
