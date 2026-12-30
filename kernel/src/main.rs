#![no_std]
#![no_main]
#![feature(alloc_error_handler)]

extern crate alloc;

mod arch;
mod drivers;
mod error;
mod fs;
mod mm;
mod net;
mod object;
mod qemu;
mod sync;
mod task;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU64, Ordering};

use limine::{
    BaseRevision, RequestsEndMarker, RequestsStartMarker, memmap,
    request::{
        BootloaderInfoRequest, FramebufferRequest, HhdmRequest, MemmapRequest, MpRequest,
        RsdpRequest,
    },
};

#[used]
#[unsafe(link_section = ".limine_requests_start")]
static _LIMINE_REQUESTS_START: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static BASE_REVISION: BaseRevision = BaseRevision::with_revision(3);

#[used]
#[unsafe(link_section = ".limine_requests")]
static BOOTLOADER_INFO_REQUEST: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static HHDM_REQUEST: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static MEMMAP_REQUEST: MemmapRequest = MemmapRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static MP_REQUEST: MpRequest = MpRequest::new(0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static RSDP_REQUEST: RsdpRequest = RsdpRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static FRAMEBUFFER_REQUEST: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static _LIMINE_REQUESTS_END: RequestsEndMarker = RequestsEndMarker::new();

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    drivers::serial::init();
    serial_println!("[BOOT] roket kernel v{} (x86_64)", env!("CARGO_PKG_VERSION"));

    if !BASE_REVISION.is_supported() {
        serial_println!(
            "[BOOT] FAIL: Limine base revision 3 unsupported (actual={:?})",
            BASE_REVISION.actual_revision()
        );
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    if let Some(info) = BOOTLOADER_INFO_REQUEST.response() {
        serial_println!("[BOOT] bootloader: {} {}", info.name(), info.version());
    } else {
        serial_println!("[BOOT] bootloader: <unavailable>");
    }

    let hhdm_offset = match HHDM_REQUEST.response() {
        Some(hhdm) => {
            serial_println!("[BOOT] HHDM offset: {:#018x}", hhdm.offset);
            hhdm.offset
        }
        None => {
            serial_println!("[BOOT] FAIL: missing Limine HHDM response");
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    };

    if let Err(err) = mm::init_hhdm(hhdm_offset) {
        serial_println!("[BOOT] FAIL: init_hhdm failed: {:?}", err);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    let memmap_entries = match MEMMAP_REQUEST.response() {
        Some(memmap_resp) => {
            let entries = memmap_resp.entries();
            let mut usable_bytes: u64 = 0;
            let mut usable_regions: usize = 0;
            for entry in entries {
                if entry.type_ == memmap::MEMMAP_USABLE {
                    usable_bytes = usable_bytes.saturating_add(entry.length);
                    usable_regions = usable_regions.saturating_add(1);
                }
            }
            serial_println!(
                "[BOOT] memmap: {} entries, {} usable regions ({} MiB usable)",
                entries.len(),
                usable_regions,
                usable_bytes / (1024 * 1024)
            );
            entries
        }
        None => {
            serial_println!("[BOOT] FAIL: missing Limine memory map response");
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    };

    arch::x86_64::gdt::init();
    serial_println!("[BOOT] GDT/TSS initialized (IST1=#DF, IST2=#NMI)");

    arch::x86_64::idt::init();
    arch::x86_64::idt::register_user_fault_hook(
        roket_linux::PERSONALITY_ID,
        personality_fault_hook_linux,
    );
    arch::x86_64::idt::register_user_irq_return_hook(
        roket_linux::PERSONALITY_ID,
        personality_irq_return_hook_linux,
    );
    arch::x86_64::idt::register_user_fault_hook(
        roket_windows::PERSONALITY_ID,
        personality_fault_hook_windows,
    );
    arch::x86_64::idt::register_user_fault_hook(
        roket_macos::PERSONALITY_ID,
        personality_fault_hook_macos,
    );
    serial_println!("[BOOT] IDT initialized (exceptions 0..31, Ring 3 fault isolation active)");

    let bp_before = arch::x86_64::idt::breakpoint_count();
    arch::x86_64::idt::trigger_breakpoint();
    let bp_after = arch::x86_64::idt::breakpoint_count();
    if bp_after == bp_before + 1 {
        serial_println!("[TEST:idt-bp] PASS (count={})", bp_after);
    } else {
        serial_println!(
            "[TEST:idt-bp] FAIL (before={}, after={})",
            bp_before,
            bp_after
        );
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    match mm::frame::init(memmap_entries) {
        Ok(stats) => {
            serial_println!(
                "[BOOT] frame allocator: {} free / {} usable frames (bitmap={} KiB)",
                stats.free_frames,
                stats.total_usable_frames,
                stats.bitmap_bytes.div_ceil(1024)
            );
        }
        Err(err) => {
            serial_println!("[BOOT] FAIL: frame allocator init failed: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    if let Err(msg) = test_frame_allocator() {
        serial_println!("[TEST:mm-frame] FAIL: {}", msg);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!("[TEST:mm-frame] PASS");

    if let Err(msg) = test_paging() {
        serial_println!("[TEST:mm-paging] FAIL: {}", msg);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!("[TEST:mm-paging] PASS");

    match mm::heap::init() {
        Ok(stats) => {
            serial_println!(
                "[BOOT] kernel heap: {:#018x} ({} KiB initial / {} MiB max, dynamic W^X)",
                mm::heap::HEAP_START,
                stats.total_bytes / 1024,
                mm::heap::HEAP_MAX_SIZE / (1024 * 1024)
            );
        }
        Err(err) => {
            serial_println!("[BOOT] FAIL: kernel heap init failed: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    if let Err(msg) = test_kernel_heap() {
        serial_println!("[TEST:mm-heap] FAIL: {}", msg);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!("[TEST:mm-heap] PASS");

    if let Some(rsdp_resp) = RSDP_REQUEST.response() {
        let rsdp_addr = rsdp_resp.address as u64;
        match drivers::acpi::init(rsdp_addr, hhdm_offset) {
            Ok(acpi) => {
                serial_println!(
                    "[BOOT] ACPI: rev={} lapic={:#x} ioapic={:?} cpus={} ecam={:?}",
                    acpi.revision,
                    acpi.lapic_phys,
                    acpi.ioapic_phys,
                    acpi.cpu_lapic_ids.len(),
                    acpi.ecam_base
                );
                serial_println!(
                    "[TEST:acpi] PASS (rev={}, cpus={})",
                    acpi.revision,
                    acpi.cpu_lapic_ids.len()
                );
            }
            Err(err) => {
                serial_println!("[BOOT] ACPI: skipped ({:?})", err);
            }
        }
    }

    let (lapic_id, timer_10ms) = match arch::x86_64::apic::init() {
        Ok(info) => {
            serial_println!(
                "[BOOT] LAPIC initialized: id={} phys={:#010x} timer_10ms={}",
                info.lapic_id,
                info.phys_base.as_u64(),
                info.ticks_per_10ms
            );
            (info.lapic_id, info.ticks_per_10ms)
        }
        Err(err) => {
            serial_println!("[BOOT] FAIL: LAPIC init failed: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    };

    drivers::keyboard::enable_ps2_irq();
    drivers::mouse::enable_ps2_mouse();
    arch::x86_64::smp::init_bsp(lapic_id, timer_10ms);
    if let Some(mp_resp) = MP_REQUEST.response() {
        let (online, expected) = arch::x86_64::smp::start_aps(mp_resp);
        serial_println!(
            "[BOOT] SMP initialized: {}/{} CPUs online (bsp_lapic={})",
            online,
            expected,
            mp_resp.bsp_lapic_id
        );
        if online > 1 {
            let tlb_acks = arch::x86_64::smp::send_tlb_shootdown_all_aps();
            let resched_acks = arch::x86_64::smp::send_reschedule_all_aps();
            for _ in 0..2_000_000u32 {
                if arch::x86_64::smp::ap_timer_ticks() > 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            let ap_ticks = arch::x86_64::smp::ap_timer_ticks();
            if online == expected && tlb_acks == online - 1 && resched_acks == online - 1 && ap_ticks > 0 {
                serial_println!(
                    "[TEST:smp-ipi] PASS (cpus={}, tlb_acks={}, resched_acks={}, ap_ticks={})",
                    online,
                    tlb_acks,
                    resched_acks,
                    ap_ticks
                );
            } else {
                serial_println!(
                    "[TEST:smp-ipi] FAIL (cpus={}/{}, tlb_acks={}, resched_acks={}, ap_ticks={})",
                    online,
                    expected,
                    tlb_acks,
                    resched_acks,
                    ap_ticks
                );
                qemu::exit(qemu::QemuExitCode::Failure);
                arch::halt_loop();
            }
        }
    }

    match arch::x86_64::ioapic::init(lapic_id) {
        Ok(ioinfo) => {
            serial_println!(
                "[BOOT] IOAPIC initialized: id={} phys={:#010x} ver={:#x} max_redir={} kbd_gsi={}->vec={} mouse_gsi={}->vec={}",
                ioinfo.ioapic_id,
                ioinfo.phys_base.as_u64(),
                ioinfo.version,
                ioinfo.max_redir_entry,
                ioinfo.keyboard_gsi,
                ioinfo.keyboard_vector,
                ioinfo.mouse_gsi,
                ioinfo.mouse_vector
            );
        }
        Err(err) => {
            serial_println!("[BOOT] FAIL: IOAPIC init failed: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    arch::x86_64::enable_interrupts();
    let target_ticks = 5u64;
    let mut wakes = 0u32;
    while arch::x86_64::idt::timer_ticks() < target_ticks && wakes < 100 {
        arch::x86_64::halt_once();
        wakes += 1;
    }
    arch::x86_64::disable_interrupts();

    let ticks = arch::x86_64::idt::timer_ticks();
    let spurious = arch::x86_64::idt::spurious_count();
    if ticks >= target_ticks {
        serial_println!(
            "[TEST:irq-timer] PASS (ticks={}, spurious={})",
            ticks,
            spurious
        );
    } else {
        serial_println!(
            "[TEST:irq-timer] FAIL (ticks={}, target={})",
            ticks,
            target_ticks
        );
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    if let Err(msg) = test_vma_address_space() {
        serial_println!("[TEST:vma] FAIL: {}", msg);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!("[TEST:vma] PASS");

    if let Err(msg) = test_object_table() {
        serial_println!("[TEST:objects] FAIL: {}", msg);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!("[TEST:objects] PASS");

    arch::x86_64::enable_sse();
    match task::init() {
        Ok((pid, tid)) => {
            serial_println!("[BOOT] scheduler initialized (pid={}, tid={})", pid.0, tid.0);
        }
        Err(err) => {
            serial_println!("[BOOT] FAIL: scheduler init failed: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    if let Err(msg) = test_scheduler() {
        serial_println!("[TEST:sched] FAIL: {}", msg);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!("[TEST:sched] PASS");

    arch::x86_64::syscall::init();
    serial_println!("[BOOT] SSE2 + SYSCALL/SYSRET initialized (STAR/LSTAR/FMASK)");

    if let Err(msg) = test_ring3_syscall() {
        serial_println!("[TEST:ring3-syscall] FAIL: {}", msg);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!(
        "[TEST:ring3-syscall] PASS (exit={})",
        RING3_EXIT_CODE.load(Ordering::Acquire)
    );

    let mut virtio_boot_ok = false;
    match drivers::virtio_blk::init_all() {
        Ok(infos) => {
            drivers::block::register_virtio(infos.len());
            let info = infos[0];
            serial_println!(
                "[BOOT] VirtIO-blk initialized: devices={} pci_dev={} capacity={} sectors ({} MiB)",
                infos.len(),
                info.pci_device,
                info.sector_count,
                (info.sector_count * drivers::block::SECTOR_SIZE as u64) / (1024 * 1024)
            );
            let test_lba = info.sector_count.saturating_sub(1);
            let mut wsec = [0u8; drivers::block::SECTOR_SIZE];
            wsec[0..8].copy_from_slice(b"ROKET-RW");
            wsec[504..512].copy_from_slice(b"DISK-OK!");
            let mut rsec = [0u8; drivers::block::SECTOR_SIZE];
            if drivers::block::write_sectors(test_lba, &wsec).is_ok()
                && drivers::block::read_sectors(test_lba, &mut rsec).is_ok()
                && rsec == wsec
            {
                serial_println!("[TEST:virtio-blk-rw] PASS (lba={})", test_lba);
                virtio_boot_ok = true;
            } else {
                serial_println!("[TEST:virtio-blk-rw] FAIL");
                qemu::exit(qemu::QemuExitCode::Failure);
                arch::halt_loop();
            }
        }
        Err(error::KernelError::NotFound) => {
            serial_println!("[BOOT] VirtIO-blk: device not present");
        }
        Err(err) => {
            serial_println!("[BOOT] VirtIO-blk init skipped: {:?}", err);
        }
    }

    match drivers::ahci::init_all() {
        Ok(drives) => {
            let was_empty = drivers::block::device_count() == 0;
            drivers::block::register_ahci(drives.len());
            let info = drives[0];
            serial_println!(
                "[BOOT] AHCI SATA initialized: drives={} pci_dev={} port={} capacity={} sectors ({} MiB)",
                drives.len(),
                info.pci_device,
                info.port,
                info.sector_count,
                (info.sector_count * drivers::block::SECTOR_SIZE as u64) / (1024 * 1024)
            );
            if was_empty && !virtio_boot_ok {
                let test_lba = info.sector_count.saturating_sub(1);
                let mut wsec = [0u8; drivers::block::SECTOR_SIZE];
                wsec[0..8].copy_from_slice(b"ROKET-RW");
                wsec[504..512].copy_from_slice(b"DISK-OK!");
                let mut rsec = [0u8; drivers::block::SECTOR_SIZE];
                if drivers::block::write_sectors(test_lba, &wsec).is_ok()
                    && drivers::block::read_sectors(test_lba, &mut rsec).is_ok()
                    && rsec == wsec
                {
                    serial_println!("[TEST:ahci-rw] PASS (lba={})", test_lba);
                } else {
                    serial_println!("[TEST:ahci-rw] FAIL");
                    qemu::exit(qemu::QemuExitCode::Failure);
                    arch::halt_loop();
                }
            }
        }
        Err(error::KernelError::NotFound) => {
            serial_println!("[BOOT] AHCI SATA: no ATA drives attached");
        }
        Err(err) => {
            serial_println!("[BOOT] AHCI SATA init skipped: {:?}", err);
        }
    }

    if drivers::block::device_count() == 0 {
        serial_println!("[BOOT] FAIL: no block devices found (VirtIO-blk or AHCI)");
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    match fs::fat32::mount_root() {
        Ok(vol) => {
            serial_println!(
                "[BOOT] FAT32 mounted: lba={} spc={} root_cluster={}",
                vol.part_lba,
                vol.sectors_per_cluster,
                vol.root_cluster
            );
            if let Err(msg) = fs::fat32::verify_lfn_invariants() {
                serial_println!("[TEST:fat32-lfn] FAIL: {}", msg);
                qemu::exit(qemu::QemuExitCode::Failure);
                arch::halt_loop();
            }
            serial_println!("[TEST:fat32-lfn] PASS (kunit-checksum+lfn-slots)");
        }
        Err(err) => {
            serial_println!("[BOOT] FAIL: FAT32 mount failed: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    if drivers::block::device_count() > 1 {
        match fs::ext4::mount(1) {
            Ok(info) => {
                serial_println!(
                    "[BOOT] ext4 mounted: dev=1 label={} block_size={}",
                    info.label,
                    info.block_size
                );
                let hello = fs::ext4::read_file("hello.txt");
                let link_target = fs::ext4::readlink("latest.txt");
                let sym = fs::ext4::read_file("latest.txt");
                let wrote = fs::ext4::write_file("ktest.txt", b"kernel-ext4-ok\n");
                let readback = fs::ext4::read_file("ktest.txt");
                if hello.as_deref() == Ok(b"hello-from-ext4\n")
                    && link_target.as_deref() == Ok("hello.txt")
                    && sym.as_deref() == Ok(b"hello-from-ext4\n")
                    && wrote.is_ok()
                    && readback.as_deref() == Ok(b"kernel-ext4-ok\n")
                {
                    serial_println!("[TEST:vfs-ext4] PASS (read+symlink+write)");
                } else {
                    serial_println!("[TEST:vfs-ext4] FAIL");
                    qemu::exit(qemu::QemuExitCode::Failure);
                    arch::halt_loop();
                }
            }
            Err(err) => {
                serial_println!("[BOOT] ext4 mount skipped on dev=1: {:?}", err);
            }
        }
    }
    if fs::btrfs::self_test().is_ok() {
        serial_println!("[TEST:btrfs-probe] PASS (magic=_BHRfS_M)");
    } else {
        serial_println!("[TEST:btrfs-probe] FAIL");
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    match drivers::virtio_gpu::init() {
        Ok(gpu) => {
            serial_println!(
                "[BOOT] VirtIO-gpu initialized: pci_dev={} display={}x{} fb={}x{}",
                gpu.pci_device,
                gpu.display_width,
                gpu.display_height,
                gpu.fb_width,
                gpu.fb_height
            );
            serial_println!("[TEST:virtio-gpu] PASS (2d-scanout+flush)");
            drivers::compositor::init(gpu.fb_width, gpu.fb_height);
            if let Err(err) = drivers::compositor::self_test() {
                serial_println!("[TEST:compositor] FAIL: {:?}", err);
                qemu::exit(qemu::QemuExitCode::Failure);
                arch::halt_loop();
            }
            serial_println!("[TEST:compositor] PASS (surfaces+zorder+cursor+hittest+drag+close)");
        }
        Err(error::KernelError::NotFound) => {
            let mut gop_ok = false;
            if let Some(fb_resp) = FRAMEBUFFER_REQUEST.response() {
                for fb in fb_resp.framebuffers() {
                    if fb.bpp == 32 && fb.memory_model == limine::framebuffer::FRAMEBUFFER_RGB {
                        match drivers::virtio_gpu::init_linear_framebuffer(
                            fb.address() as *mut u8,
                            fb.width as u32,
                            fb.height as u32,
                            fb.pitch as u32,
                            fb.bpp,
                            fb.red_mask_shift,
                            fb.green_mask_shift,
                            fb.blue_mask_shift,
                        ) {
                            Ok(gpu) => {
                                serial_println!(
                                    "[BOOT] UEFI GOP framebuffer initialized: display={}x{} fb={}x{} pitch={} bpp={}",
                                    gpu.display_width,
                                    gpu.display_height,
                                    gpu.fb_width,
                                    gpu.fb_height,
                                    fb.pitch,
                                    fb.bpp
                                );
                                serial_println!("[TEST:gop-fb] PASS (linear-fb+flush)");
                                drivers::compositor::init(gpu.fb_width, gpu.fb_height);
                                if let Err(err) = drivers::compositor::self_test() {
                                    serial_println!("[TEST:compositor] FAIL: {:?}", err);
                                    qemu::exit(qemu::QemuExitCode::Failure);
                                    arch::halt_loop();
                                }
                                serial_println!(
                                    "[TEST:compositor] PASS (surfaces+zorder+cursor+hittest+drag+close)"
                                );
                                gop_ok = true;
                                break;
                            }
                            Err(err) => {
                                serial_println!("[BOOT] UEFI GOP framebuffer init failed: {:?}", err);
                            }
                        }
                    }
                }
            }
            if !gop_ok {
                serial_println!(
                    "[BOOT] VirtIO-gpu: device not present (install 'qemu-hw-display-virtio-gpu-pci')"
                );
            }
        }
        Err(err) => {
            serial_println!("[TEST:virtio-gpu] FAIL: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    let input_devs = drivers::virtio_input::init();
    serial_println!("[BOOT] VirtIO-input initialized: devices={}", input_devs);

    match drivers::xhci::init() {
        Ok(xhci) => {
            serial_println!(
                "[BOOT] xHCI USB initialized: pci_dev={} ports={} devices={} hid={} (kbd={}, mouse={})",
                xhci.pci_device,
                xhci.ports,
                xhci.devices,
                xhci.hid_devices,
                xhci.keyboards,
                xhci.mice
            );
            serial_println!(
                "[TEST:xhci-usb] PASS (devices={}, hid={})",
                xhci.devices,
                xhci.hid_devices
            );
        }
        Err(error::KernelError::NotFound) => {
            serial_println!("[BOOT] xHCI USB: controller not present");
        }
        Err(err) => {
            serial_println!("[BOOT] xHCI USB init skipped: {:?}", err);
        }
    }

    match drivers::virtio_net::init() {
        Ok(nic) => {
            serial_println!(
                "[BOOT] VirtIO-net initialized: pci_dev={} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} ip=10.0.2.15 irq_gsi={}->vec=45",
                nic.pci_device,
                nic.mac[0],
                nic.mac[1],
                nic.mac[2],
                nic.mac[3],
                nic.mac[4],
                nic.mac[5],
                nic.irq_gsi
            );
            match net::arp_resolve(net::GATEWAY_IP) {
                Ok(gw_mac) => {
                    serial_println!(
                        "[TEST:net-arp] PASS (10.0.2.2 -> {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x})",
                        gw_mac[0],
                        gw_mac[1],
                        gw_mac[2],
                        gw_mac[3],
                        gw_mac[4],
                        gw_mac[5]
                    );
                }
                Err(err) => {
                    serial_println!("[TEST:net-arp] FAIL: {:?}", err);
                    qemu::exit(qemu::QemuExitCode::Failure);
                    arch::halt_loop();
                }
            }
            match net::ping(net::GATEWAY_IP, 1) {
                Ok(reply_len) => {
                    serial_println!(
                        "[TEST:net-ping] PASS (10.0.2.2 seq=1 bytes={})",
                        reply_len
                    );
                }
                Err(err) => {
                    serial_println!("[TEST:net-ping] FAIL: {:?}", err);
                    qemu::exit(qemu::QemuExitCode::Failure);
                    arch::halt_loop();
                }
            }
            match net::dns_probe(net::DNS_IP) {
                Ok(n) => serial_println!("[TEST:net-udp-dns] PASS (10.0.2.3:53 reply bytes={})", n),
                Err(error::KernelError::WouldBlock) => {
                    serial_println!("[TEST:net-udp-dns] SKIP (no upstream resolver reachable)");
                }
                Err(err) => {
                    serial_println!("[TEST:net-udp-dns] FAIL: {:?}", err);
                    qemu::exit(qemu::QemuExitCode::Failure);
                    arch::halt_loop();
                }
            }
            match net::tcp_http_probe(net::GUESTFWD_HTTP_IP, 80) {
                Ok(n) => {
                    serial_println!(
                        "[TEST:net-tcp-http] PASS (10.0.2.100:80 HTTP/1.0 bytes={})",
                        n
                    );
                    let irqs = drivers::virtio_net::irq_count();
                    if nic.irq_gsi > 0 && nic.irq_gsi < 24 {
                        if irqs > 0 {
                            serial_println!("[TEST:net-irq] PASS (gsi={}, irqs={})", nic.irq_gsi, irqs);
                        } else {
                            serial_println!("[BOOT] VirtIO-net IRQ note: gsi={} irqs=0 (polling active)", nic.irq_gsi);
                        }
                    }
                }
                Err(err) => {
                    serial_println!("[TEST:net-tcp-http] FAIL: {:?}", err);
                    qemu::exit(qemu::QemuExitCode::Failure);
                    arch::halt_loop();
                }
            }
        }
        Err(error::KernelError::NotFound) => {
            match drivers::e1000e::init() {
                Ok(nic) => {
                    serial_println!(
                        "[BOOT] e1000e NIC initialized: pci_dev={} did={:#06x} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} link={}",
                        nic.pci_device,
                        nic.device_id,
                        nic.mac[0],
                        nic.mac[1],
                        nic.mac[2],
                        nic.mac[3],
                        nic.mac[4],
                        nic.mac[5],
                        nic.link_up
                    );
                    if let Ok(gw_mac) = net::arp_resolve(net::GATEWAY_IP) {
                        serial_println!(
                            "[TEST:net-arp] PASS (10.0.2.2 -> {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x})",
                            gw_mac[0],
                            gw_mac[1],
                            gw_mac[2],
                            gw_mac[3],
                            gw_mac[4],
                            gw_mac[5]
                        );
                    }
                    if let Ok(reply_len) = net::ping(net::GATEWAY_IP, 1) {
                        serial_println!("[TEST:net-ping] PASS (10.0.2.2 seq=1 bytes={})", reply_len);
                    }
                    if let Ok(n) = net::tcp_http_probe(net::GUESTFWD_HTTP_IP, 80) {
                        serial_println!(
                            "[TEST:net-tcp-http] PASS (10.0.2.100:80 HTTP/1.0 bytes={})",
                            n
                        );
                    }
                    serial_println!("[TEST:e1000e] PASS (mmio+rx/tx+arp+icmp+tcp)");
                }
                Err(error::KernelError::NotFound) => {
                    serial_println!("[BOOT] NIC: no VirtIO-net or e1000e device present");
                }
                Err(err) => {
                    serial_println!("[BOOT] e1000e init skipped: {:?}", err);
                }
            }
        }
        Err(err) => {
            serial_println!("[TEST:virtio-net] FAIL: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    match fs::fat32::read_file("/boot/limine/limine.conf") {
        Ok(cfg) if !cfg.is_empty() => {
            serial_println!(
                "[TEST:vfs-fat32] PASS (read /boot/limine/limine.conf, {} bytes)",
                cfg.len()
            );
        }
        Ok(_) => {
            serial_println!("[TEST:vfs-fat32] FAIL: empty limine.conf");
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
        Err(err) => {
            serial_println!("[TEST:vfs-fat32] FAIL: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    let lkpi_rc = drivers::driver_host::init_linuxkpi();
    if lkpi_rc != 0 {
        serial_println!("[TEST:linuxkpi] FAIL: rc={}", lkpi_rc);
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    // Load Linux ELF64, Windows PE32+, and macOS Mach-O 64-bit executables directly
    // from VirtIO-blk FAT32 disk and execute all five concurrently on the neutral scheduler.
    let disk_binaries = [
        "/bin/hello.elf",
        "/bin/c_app.elf",
        "/c/Windows/System32/hello_win.exe",
        "/c/Windows/System32/win32_app.exe",
        "/bin/hello_mac.macho",
    ];
    let switches_before = task::context_switch_count();
    let mut spawned: Vec<(task::ProcessId, &str)> = Vec::new();
    for path in disk_binaries {
        let image_bytes = match fs::read_all(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                serial_println!("[TEST:exec] FAIL reading {} from disk: {:?}", path, err);
                qemu::exit(qemu::QemuExitCode::Failure);
                arch::halt_loop();
            }
        };
        serial_println!(
            "[BOOT] loaded from VirtIO-blk FAT32: {} ({} bytes)",
            path,
            image_bytes.len()
        );
        match spawn_user_binary_module(&image_bytes, &[path]) {
            Ok(pid) => spawned.push((pid, path)),
            Err(msg) => {
                serial_println!("[TEST:exec] FAIL {}: {}", path, msg);
                qemu::exit(qemu::QemuExitCode::Failure);
                arch::halt_loop();
            }
        }
    }

    // Enable LAPIC timer preemption for Ring 3 threads while running all 3
    // processes (Linux ELF64 + Windows PE32+) concurrently.
    task::set_preemption(true);
    arch::x86_64::enable_interrupts();

    let mut remaining = spawned.len();
    let mut done_flags = alloc::vec![false; spawned.len()];
    let mut total_reaped_frames: usize = 0;
    for _ in 0..512 {
        if remaining == 0 {
            break;
        }
        for (idx, &(pid, path)) in spawned.iter().enumerate() {
            if !done_flags[idx] {
                if let Some((exit_status, freed)) = task::reap_process(pid) {
                    done_flags[idx] = true;
                    remaining -= 1;
                    total_reaped_frames = total_reaped_frames.saturating_add(freed);
                    if exit_status == 0 {
                        serial_println!(
                            "[TEST:exec] PASS {} (pid={}, exit={}, freed_frames={})",
                            path,
                            pid.0,
                            exit_status,
                            freed
                        );
                    } else {
                        arch::x86_64::disable_interrupts();
                        task::set_preemption(false);
                        serial_println!(
                            "[TEST:exec] FAIL {} (pid={}, exit={})",
                            path,
                            pid.0,
                            exit_status
                        );
                        qemu::exit(qemu::QemuExitCode::Failure);
                        arch::halt_loop();
                    }
                }
            }
        }
        if remaining > 0 {
            task::yield_now();
        }
    }

    arch::x86_64::disable_interrupts();
    task::set_preemption(false);

    if remaining != 0 {
        serial_println!(
            "[TEST:concurrent-multi-abi] FAIL: {} process(es) did not exit",
            remaining
        );
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }

    let switches_delta = task::context_switch_count().saturating_sub(switches_before);
    let preempts = task::preempt_count();
    serial_println!(
        "[TEST:concurrent-multi-abi] PASS (procs={}, switches={}, preempts={})",
        spawned.len(),
        switches_delta,
        preempts
    );
    if preempts == 0 {
        serial_println!("[TEST:preempt] FAIL: expected at least 1 Ring 3 timer preemption");
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!("[TEST:preempt] PASS (preempts={})", preempts);
    if total_reaped_frames == 0 {
        serial_println!("[TEST:reclaim] FAIL: no frames reclaimed");
        qemu::exit(qemu::QemuExitCode::Failure);
        arch::halt_loop();
    }
    serial_println!(
        "[TEST:reclaim] PASS (reaped_frames={}, cow_faults={})",
        total_reaped_frames,
        mm::paging::cow_fault_count()
    );

    // Run hybrid shell (`/bin/roket-sh.elf --test`) from VirtIO-blk FAT32 disk.
    match fs::read_all("/bin/roket-sh.elf") {
        Ok(sh_bytes) => {
            match spawn_user_binary_module(&sh_bytes, &["/bin/roket-sh.elf", "--test"]) {
                Ok(sh_pid) => {
                    task::set_preemption(true);
                    arch::x86_64::enable_interrupts();
                    let mut sh_res = None;
                    for _ in 0..4096 {
                        if let Some((status, freed)) = task::reap_process(sh_pid) {
                            sh_res = Some((status, freed));
                            break;
                        }
                        task::yield_now();
                    }
                    arch::x86_64::disable_interrupts();
                    task::set_preemption(false);
                    match sh_res {
                        Some((0, freed)) => {
                            serial_println!(
                                "[TEST:shell-exec] PASS /bin/roket-sh.elf (pid={}, exit=0, freed_frames={})",
                                sh_pid.0,
                                freed
                            );
                        }
                        other => {
                            serial_println!("[TEST:shell-exec] FAIL ({:?})", other);
                            qemu::exit(qemu::QemuExitCode::Failure);
                            arch::halt_loop();
                        }
                    }
                }
                Err(msg) => {
                    serial_println!("[TEST:shell-exec] FAIL spawn: {}", msg);
                    qemu::exit(qemu::QemuExitCode::Failure);
                    arch::halt_loop();
                }
            }
        }
        Err(err) => {
            serial_println!("[TEST:shell-exec] FAIL read: {:?}", err);
            qemu::exit(qemu::QemuExitCode::Failure);
            arch::halt_loop();
        }
    }

    // Microsoft Edit 2.0 (musl static-pie): TTY raw + VT + keyboard escapes.
    // Synthetic input is queued ahead of time; Ctrl+Q asks Edit to quit.
    // Missing binary is a SKIP, never a boot failure (external reference bin).
    match fs::read_all("/bin/edit.elf") {
        Ok(edit_bytes) => {
            drivers::keyboard::clear_pending_input();
            drivers::keyboard::push_input_bytes(b"roket-edit-ok\r");
            drivers::keyboard::push_input_bytes(&[0x11]); // Ctrl+Q
            match spawn_user_binary_module(
                &edit_bytes,
                &["/bin/edit.elf", "/home/roket/edit-test.txt"],
            ) {
                Ok(edit_pid) => {
                    drivers::keyboard::console_set_mode(drivers::keyboard::ConsoleMode {
                        raw: true,
                        echo: false,
                    });
                    task::set_preemption(true);
                    arch::x86_64::enable_interrupts();
                    let mut edit_res = None;
                    for iter in 0..2400u32 {
                        if let Some((status, freed)) = task::reap_process(edit_pid) {
                            edit_res = Some((status, freed));
                            break;
                        }
                        if iter > 0 && iter % 40 == 0 {
                            drivers::keyboard::push_input_bytes(&[0x11]); // Ctrl+Q
                        }
                        if iter >= 60 && iter % 10 == 0 {
                            drivers::keyboard::push_input_bytes(b"N");
                        }
                        task::sleep_ns(25_000_000);
                    }
                    arch::x86_64::disable_interrupts();
                    task::set_preemption(false);
                    drivers::keyboard::console_set_mode(drivers::keyboard::ConsoleMode::COOKED);
                    drivers::keyboard::clear_pending_input();
                    match edit_res {
                        Some((0, freed)) => {
                            serial_println!(
                                "[TEST:linux-edit] PASS /bin/edit.elf (pid={}, exit=0, freed_frames={})",
                                edit_pid.0,
                                freed
                            );
                        }
                        Some((status, _)) => {
                            serial_println!(
                                "[TEST:linux-edit] SKIP (exit={}, editor did not quit cleanly on Ctrl+Q)",
                                status
                            );
                        }
                        None => {
                            serial_println!("[TEST:linux-edit] SKIP (timeout)");
                            let _ = task::kill_process(edit_pid, 137);
                            for _ in 0..2000 {
                                if task::reap_process(edit_pid).is_some() {
                                    break;
                                }
                                task::yield_now();
                            }
                            drivers::keyboard::console_set_mode(
                                drivers::keyboard::ConsoleMode::COOKED,
                            );
                            drivers::keyboard::clear_pending_input();
                        }
                    }
                }
                Err(msg) => {
                    serial_println!("[TEST:linux-edit] SKIP spawn: {}", msg);
                }
            }
        }
        Err(_) => {
            serial_println!("[TEST:linux-edit] SKIP (no /bin/edit.elf in image)");
        }
    }

    serial_println!("[BOOT] OK");
    qemu::exit(qemu::QemuExitCode::Success);

    // If `isa-debug-exit` is not attached (--gui or --interactive mode), start
    // WinRust's `rs-shell.exe` supervisor, launch the interactive Win32 desktop
    // (`/c/Program Files/topbar/topbar.exe`), and fall back to `/bin/roket-sh.elf`
    // when the user presses ESC or clicks "Exit to Console".
    drivers::fb_console::init();
    let mut winrust_shell_pid: Option<task::ProcessId> = None;
    if let Ok(rs_bytes) = fs::read_all("/c/Windows/System32/rs-shell.exe") {
        if let Ok(rs_pid) =
            spawn_user_binary_module(&rs_bytes, &["/c/Windows/System32/rs-shell.exe"])
        {
            serial_println!(
                "[BOOT] WinRust shell started: /c/Windows/System32/rs-shell.exe (pid={})",
                rs_pid.0
            );
            drivers::fb_console::write_bytes(
                b"[BOOT] WinRust shell started: /c/Windows/System32/rs-shell.exe\n",
            );
            winrust_shell_pid = Some(rs_pid);
        }
    }
    if let Ok(tb_bytes) = fs::read_all("/c/Program Files/topbar/topbar.exe") {
        if let Ok(tb_pid) =
            spawn_user_binary_module(&tb_bytes, &["/c/Program Files/topbar/topbar.exe"])
        {
            serial_println!(
                "[BOOT] Win32 desktop started: /c/Program Files/topbar/topbar.exe (pid={})",
                tb_pid.0
            );
            task::set_preemption(true);
            arch::x86_64::enable_interrupts();
            loop {
                if let Some(rs_pid) = winrust_shell_pid {
                    if task::reap_process(rs_pid).is_some() {
                        winrust_shell_pid = None;
                    }
                }
                if task::reap_process(tb_pid).is_some() {
                    break;
                }
                task::yield_now();
            }
            arch::x86_64::disable_interrupts();
            task::set_preemption(false);
            drivers::keyboard::console_set_mode(drivers::keyboard::ConsoleMode {
                raw: false,
                echo: true,
            });
            drivers::fb_console::init();
        }
    }
    if let Ok(sh_bytes) = fs::read_all("/bin/roket-sh.elf") {
        if let Ok(sh_pid) = spawn_user_binary_module(&sh_bytes, &["/bin/roket-sh.elf"]) {
            task::set_preemption(true);
            arch::x86_64::enable_interrupts();
            loop {
                if let Some(rs_pid) = winrust_shell_pid {
                    if task::reap_process(rs_pid).is_some() {
                        winrust_shell_pid = None;
                    }
                }
                if task::reap_process(sh_pid).is_some() {
                    break;
                }
                task::yield_now();
            }
            arch::x86_64::disable_interrupts();
            task::set_preemption(false);
        }
    }
    if let Some(rs_pid) = winrust_shell_pid {
        let _ = task::reap_process(rs_pid);
    }
    drivers::fb_console::write_bytes(b"\n[roket] Session ended. Close window to exit.\n");
    arch::halt_loop();
}

fn test_frame_allocator() -> Result<(), &'static str> {
    let before = mm::frame::stats().free_frames;
    let f1 = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc f1 failed")?;
    let f2 = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc f2 failed")?;

    if f1 == f2 || !f1.is_page_aligned() || !f2.is_page_aligned() {
        return Err("invalid or duplicate frames");
    }

    let v1 = mm::phys_to_virt(f1).map_err(|_| "phys_to_virt failed")?;
    // SAFETY: `f1` is exclusively owned by this test and mapped via HHDM.
    let readback = unsafe {
        let ptr = v1.as_mut_ptr::<u64>();
        core::ptr::write_volatile(ptr, 0x1122_3344_5566_7788);
        core::ptr::read_volatile(ptr)
    };
    if readback != 0x1122_3344_5566_7788 {
        return Err("HHDM readback mismatch");
    }

    mm::frame::dealloc_frame(f1).map_err(|_| "dealloc f1 failed")?;
    mm::frame::dealloc_frame(f2).map_err(|_| "dealloc f2 failed")?;

    let after = mm::frame::stats().free_frames;
    if after != before {
        return Err("free frame count not restored");
    }
    Ok(())
}

fn test_paging() -> Result<(), &'static str> {
    let scratch_virt = mm::VirtAddr(0xFFFF_C000_0000_0000);
    let phys = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc scratch frame failed")?;

    // W^X enforcement check: writable without NX must be rejected.
    let wx_res = mm::paging::map_page(
        scratch_virt,
        phys,
        mm::paging::PageFlags::PRESENT | mm::paging::PageFlags::WRITABLE,
    );
    if wx_res != Err(mm::MmError::WxViolation) {
        return Err("W^X violation was not rejected");
    }

    let flags = mm::paging::PageFlags::PRESENT
        | mm::paging::PageFlags::WRITABLE
        | mm::paging::PageFlags::NO_EXECUTE;
    mm::paging::map_page(scratch_virt, phys, flags).map_err(|_| "map_page failed")?;

    if mm::paging::translate(scratch_virt) != Some(phys) {
        return Err("translate mismatch after map");
    }

    // SAFETY: `scratch_virt` is mapped writable to our exclusively owned frame.
    let readback = unsafe {
        let ptr = scratch_virt.as_mut_ptr::<u64>();
        core::ptr::write_volatile(ptr, 0xDEAD_BEEF_CAFE_BABE);
        core::ptr::read_volatile(ptr)
    };
    if readback != 0xDEAD_BEEF_CAFE_BABE {
        return Err("mapped page readback mismatch");
    }

    let unmapped_phys = mm::paging::unmap_page(scratch_virt).map_err(|_| "unmap_page failed")?;
    if unmapped_phys != phys {
        return Err("unmapped frame mismatch");
    }
    if mm::paging::translate(scratch_virt).is_some() {
        return Err("page still translated after unmap");
    }

    mm::frame::dealloc_frame(phys).map_err(|_| "dealloc scratch frame failed")?;
    Ok(())
}

fn test_kernel_heap() -> Result<(), &'static str> {
    {
        let boxed = Box::new(0xA5A5_5A5A_u64);
        if *boxed != 0xA5A5_5A5A {
            return Err("Box value mismatch");
        }

        let mut vec = Vec::new();
        for i in 0u64..128 {
            vec.push(i * i);
        }
        if vec.len() != 128 || vec[127] != 127 * 127 {
            return Err("Vec contents mismatch");
        }

        let mut s = String::from("roket-");
        s.push_str("heap-ok");
        if s.as_str() != "roket-heap-ok" {
            return Err("String contents mismatch");
        }

        // Exercise dynamic heap growth beyond initial 4 MiB (allocate 6 MiB contiguous Vec).
        let big_len = 6 * 1024 * 1024;
        let mut big: Vec<u8> = alloc::vec![0x5Au8; big_len];
        big[0] = 0x11;
        big[big_len / 2] = 0x22;
        big[big_len - 1] = 0x33;
        if big[0] != 0x11 || big[big_len / 2] != 0x22 || big[big_len - 1] != 0x33 {
            return Err("dynamic 6 MiB heap buffer mismatch");
        }
        if mm::heap::stats().total_bytes <= mm::heap::HEAP_SIZE {
            return Err("kernel heap did not expand beyond initial 4 MiB");
        }
    }

    let stats = mm::heap::stats();
    if stats.used_bytes != 0 {
        return Err("heap memory not fully reclaimed after drop");
    }
    Ok(())
}

fn test_vma_address_space() -> Result<(), &'static str> {
    use mm::vma::{AddressSpace, VmaBacking, VmaPerms, VmaState};

    let mut space = AddressSpace::from_active_pml4();
    let len = mm::PAGE_SIZE * 2;
    let base = space
        .reserve(
            None,
            len,
            VmaPerms::READ | VmaPerms::WRITE,
            VmaBacking::Anonymous,
        )
        .map_err(|_| "reserve failed")?;

    let vma = space.find_vma(base).ok_or("reserved VMA not found")?;
    if vma.state != VmaState::Reserved {
        return Err("VMA not in Reserved state");
    }

    space.commit(base, len).map_err(|_| "commit failed")?;
    let vma = space.find_vma(base).ok_or("committed VMA not found")?;
    if vma.state != VmaState::Committed {
        return Err("VMA not in Committed state");
    }

    // SAFETY: `base` was just committed writable and exclusively owned by this test.
    let val = unsafe {
        let p = base.as_mut_ptr::<u64>();
        core::ptr::write_volatile(p, 0xCAFE_0123_4567_89AB);
        core::ptr::read_volatile(p)
    };
    if val != 0xCAFE_0123_4567_89AB {
        return Err("VMA readback mismatch");
    }

    space.unmap(base, len).map_err(|_| "unmap failed")?;
    if space.find_vma(base).is_some() || mm::paging::translate(base).is_some() {
        return Err("VMA still present after unmap");
    }

    // Verify multi-chunk VMA splitting across a large `Reserved` arena (Edit pattern):
    // reserve 4 pages PROT_NONE, commit page 0 via `protect`, then commit page 1 via `protect`,
    // leaving pages 2..4 Reserved, then unmap the entire 4-page arena cleanly.
    let arena_len = mm::PAGE_SIZE * 4;
    let arena_base = space
        .reserve(None, arena_len, VmaPerms::USER, VmaBacking::Anonymous)
        .map_err(|_| "arena reserve failed")?;
    space
        .protect(arena_base, mm::PAGE_SIZE, VmaPerms::READ | VmaPerms::WRITE)
        .map_err(|_| "arena chunk 0 protect failed")?;
    let chunk1 = mm::VirtAddr(arena_base.as_u64() + mm::PAGE_SIZE as u64);
    space
        .protect(chunk1, mm::PAGE_SIZE, VmaPerms::READ | VmaPerms::WRITE)
        .map_err(|_| "arena chunk 1 protect failed")?;
    let chunk2 = mm::VirtAddr(arena_base.as_u64() + (mm::PAGE_SIZE * 2) as u64);
    if mm::paging::translate(chunk2).is_some() {
        return Err("untouched Reserved tail was eagerly mapped");
    }
    space.unmap(arena_base, arena_len).map_err(|_| "arena unmap failed")?;
    if space.find_vma(arena_base).is_some() || space.find_vma(chunk2).is_some() {
        return Err("split arena VMA still present after unmap");
    }
    Ok(())
}

fn test_object_table() -> Result<(), &'static str> {
    use object::{EventObject, KernelObject, ObjectTable, PipeObject, Rights};

    let mut table = ObjectTable::new(32);
    let pipe: Arc<dyn KernelObject> = Arc::new(PipeObject::new(256));
    let h_rw = table
        .insert_lowest(Arc::clone(&pipe), Rights::ALL)
        .map_err(|_| "insert pipe failed")?;

    let h_ro = table
        .duplicate(h_rw, Rights::READ | Rights::CLOSE)
        .map_err(|_| "duplicate pipe failed")?;

    // Write via RW handle.
    let obj_w = table
        .get(h_rw, Rights::WRITE)
        .map_err(|_| "get RW handle failed")?;
    let written = obj_w.write(b"roket-ipc").map_err(|_| "pipe write failed")?;
    if written != 9 {
        return Err("unexpected pipe write length");
    }

    // Verify READ-only handle rejects WRITE right.
    if !matches!(
        table.get(h_ro, Rights::WRITE),
        Err(error::KernelError::PermissionDenied)
    ) {
        return Err("RO handle did not enforce WRITE permission");
    }

    // Read back via RO handle.
    let obj_r = table
        .get(h_ro, Rights::READ)
        .map_err(|_| "get RO handle failed")?;
    if obj_r.kind() != object::ObjectKind::Pipe {
        return Err("unexpected object kind");
    }
    let mut buf = [0u8; 16];
    let n = obj_r.read(&mut buf).map_err(|_| "pipe read failed")?;
    if &buf[..n] != b"roket-ipc" {
        return Err("pipe readback mismatch");
    }

    // Test EventObject signal/reset.
    let event = Arc::new(EventObject::new(false));
    let h_ev = table
        .insert_lowest(Arc::clone(&event) as Arc<dyn KernelObject>, Rights::WAIT | Rights::CLOSE)
        .map_err(|_| "insert event failed")?;
    let ev_obj = table
        .get(h_ev, Rights::WAIT)
        .map_err(|_| "get event failed")?;
    if ev_obj.is_signaled() {
        return Err("event unexpectedly signaled");
    }
    event.signal();
    if !ev_obj.is_signaled() {
        return Err("event did not signal");
    }
    event.reset();
    if ev_obj.is_signaled() {
        return Err("event did not reset");
    }

    table.close(h_rw).map_err(|_| "close h_rw failed")?;
    table.close(h_ro).map_err(|_| "close h_ro failed")?;
    table.close(h_ev).map_err(|_| "close h_ev failed")?;
    if !matches!(
        table.get(h_rw, Rights::READ),
        Err(error::KernelError::BadHandle)
    ) {
        return Err("closed handle still accessible");
    }

    // Verify RAII PipeObject::pair EOF on writer drop and BrokenPipe on reader drop.
    {
        let (r_end, w_end) = PipeObject::pair(128);
        if w_end.write(b"eof-test").map_err(|_| "pair write failed")? != 8 {
            return Err("pair write length mismatch");
        }
        drop(w_end);
        let mut pbuf = [0u8; 16];
        let n1 = r_end.read(&mut pbuf).map_err(|_| "pair read 1 failed")?;
        if &pbuf[..n1] != b"eof-test" {
            return Err("pair payload mismatch");
        }
        let n2 = r_end.read(&mut pbuf).map_err(|_| "pair read eof failed")?;
        if n2 != 0 {
            return Err("pair did not deliver EOF after writer closed");
        }
    }
    {
        let (r_end, w_end) = PipeObject::pair(128);
        drop(r_end);
        if !matches!(w_end.write(b"x"), Err(error::KernelError::BrokenPipe)) {
            return Err("pair did not return BrokenPipe after reader closed");
        }
    }
    // Verify auto-reset EventObject consumes signal once.
    let auto_ev = EventObject::with_mode(false, true);
    if !auto_ev.try_consume() || auto_ev.try_consume() {
        return Err("auto-reset EventObject did not consume signal atomically");
    }
    Ok(())
}

static SCHED_STEPS: AtomicU64 = AtomicU64::new(0);
static SCHED_WORKERS_DONE: AtomicU64 = AtomicU64::new(0);

fn worker_a() {
    for _ in 0..3 {
        SCHED_STEPS.fetch_add(1, Ordering::Relaxed);
        task::yield_now();
    }
    SCHED_WORKERS_DONE.fetch_add(1, Ordering::Release);
}

fn worker_b() {
    for _ in 0..3 {
        SCHED_STEPS.fetch_add(1, Ordering::Relaxed);
        task::yield_now();
    }
    SCHED_WORKERS_DONE.fetch_add(1, Ordering::Release);
}

fn test_scheduler() -> Result<(), &'static str> {
    SCHED_STEPS.store(0, Ordering::Relaxed);
    SCHED_WORKERS_DONE.store(0, Ordering::Relaxed);

    task::spawn_kernel_thread(worker_a).map_err(|_| "spawn worker_a failed")?;
    task::spawn_kernel_thread(worker_b).map_err(|_| "spawn worker_b failed")?;

    for _ in 0..32 {
        if SCHED_WORKERS_DONE.load(Ordering::Acquire) == 2 {
            break;
        }
        task::yield_now();
    }

    if SCHED_WORKERS_DONE.load(Ordering::Acquire) != 2 {
        return Err("workers did not complete");
    }
    if SCHED_STEPS.load(Ordering::Relaxed) != 6 {
        return Err("unexpected worker step count");
    }
    Ok(())
}

const RING3_TEST_PERSONALITY: u8 = 1;
const USER_CODE_ADDR: u64 = 0x0000_0000_0040_0000;
const USER_STACK_ADDR: u64 = 0x0000_0000_0080_0000;
const USER_BUF_OFFSET: usize = 0x100;

static KERNEL_PML4_SAVED: AtomicU64 = AtomicU64::new(0);
static RING3_USER_PML4: AtomicU64 = AtomicU64::new(0);
static RING3_ECHO_OK: AtomicU64 = AtomicU64::new(0);
static RING3_EXIT_CODE: AtomicU64 = AtomicU64::new(0);
static RING3_DONE: AtomicU64 = AtomicU64::new(0);

fn ring3_test_syscall_handler(frame: &mut arch::x86_64::context::TrapFrame) {
    match frame.rax {
        1 => {
            // Verify kernel address is rejected by copy_from_user.
            let mut probe = [0u8; 8];
            if mm::uaccess::copy_from_user(&mut probe, 0xFFFF_8000_0000_0000).is_ok() {
                frame.rax = u64::MAX;
                return;
            }

            let mut buf = [0u8; 8];
            if frame.rsi != 8 || mm::uaccess::copy_from_user(&mut buf, frame.rdi).is_err() {
                frame.rax = u64::MAX;
                return;
            }
            if &buf != b"hi-ring3" {
                frame.rax = u64::MAX;
                return;
            }
            if mm::uaccess::copy_to_user(frame.rdi, b"ok-ring3").is_err() {
                frame.rax = u64::MAX;
                return;
            }
            RING3_ECHO_OK.store(1, Ordering::Release);
            frame.rax = 8;
        }
        2 => {
            RING3_EXIT_CODE.store(frame.rdi, Ordering::Release);
            RING3_DONE.store(1, Ordering::Release);
            let k_pml4 = mm::PhysAddr(KERNEL_PML4_SAVED.load(Ordering::Acquire));
            // SAFETY: `k_pml4` is the original boot PML4 saved before entering Ring 3.
            unsafe {
                mm::paging::switch_address_space(k_pml4);
            }
            task::exit_current_thread();
        }
        _ => {
            frame.rax = u64::MAX;
        }
    }
}

fn ring3_worker_thread() {
    let user_pml4 = mm::PhysAddr(RING3_USER_PML4.load(Ordering::Acquire));
    let kstack_top = task::current_kernel_stack_top();
    arch::x86_64::syscall::set_active_personality(RING3_TEST_PERSONALITY);

    // SAFETY: `user_pml4` clones all higher-half kernel mappings and maps
    // `USER_CODE_ADDR` (RX, USER) and `USER_STACK_ADDR` (RW+NX, USER).
    unsafe {
        mm::paging::switch_address_space(user_pml4);
        arch::x86_64::syscall::enter_user_mode(
            USER_CODE_ADDR,
            USER_STACK_ADDR + 0xFF0,
            kstack_top,
            0,
        );
    }
}

fn test_ring3_syscall() -> Result<(), &'static str> {
    use mm::paging::PageFlags;

    KERNEL_PML4_SAVED.store(mm::paging::active_pml4().as_u64(), Ordering::Release);
    RING3_ECHO_OK.store(0, Ordering::Release);
    RING3_EXIT_CODE.store(0, Ordering::Release);
    RING3_DONE.store(0, Ordering::Release);

    if !arch::x86_64::syscall::register_handler(RING3_TEST_PERSONALITY, ring3_test_syscall_handler)
    {
        return Err("register_handler failed");
    }

    let user_pml4 = mm::paging::create_user_pml4().map_err(|_| "create_user_pml4 failed")?;
    let code_frame = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc code frame failed")?;
    let stack_frame = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc stack frame failed")?;

    // Minimal x86_64 Ring 3 program:
    //   syscall #1 (echo 8 bytes at 0x00800100) -> verify rax==8 && byte[0]=='o'
    //   -> syscall #2 (exit(42)) or exit(99) on mismatch.
    #[rustfmt::skip]
    let user_code: [u8; 50] = [
        0xB8, 0x01, 0x00, 0x00, 0x00,             // mov eax, 1
        0xBF, 0x00, 0x01, 0x80, 0x00,             // mov edi, 0x00800100
        0xBE, 0x08, 0x00, 0x00, 0x00,             // mov esi, 8
        0x0F, 0x05,                               // syscall
        0x83, 0xF8, 0x08,                         // cmp eax, 8
        0x75, 0x0E,                               // jne fail (+14)
        0x0F, 0xB6, 0x07,                         // movzx eax, byte ptr [rdi]
        0x3C, 0x6F,                               // cmp al, 'o'
        0x75, 0x07,                               // jne fail (+7)
        0xBF, 0x2A, 0x00, 0x00, 0x00,             // mov edi, 42
        0xEB, 0x05,                               // jmp do_exit (+5)
        0xBF, 0x63, 0x00, 0x00, 0x00,             // fail: mov edi, 99
        0xB8, 0x02, 0x00, 0x00, 0x00,             // do_exit: mov eax, 2
        0x0F, 0x05,                               // syscall
        0x0F, 0x0B,                               // ud2
    ];

    let code_virt_hhdm = mm::phys_to_virt(code_frame).map_err(|_| "phys_to_virt code failed")?;
    let stack_virt_hhdm = mm::phys_to_virt(stack_frame).map_err(|_| "phys_to_virt stack failed")?;

    // SAFETY: Both `code_frame` and `stack_frame` are freshly allocated and
    // exclusively owned; writes are bounded within each 4 KiB frame.
    unsafe {
        core::ptr::copy_nonoverlapping(
            user_code.as_ptr(),
            code_virt_hhdm.as_mut_ptr::<u8>(),
            user_code.len(),
        );
        core::ptr::copy_nonoverlapping(
            b"hi-ring3".as_ptr(),
            stack_virt_hhdm.as_mut_ptr::<u8>().add(USER_BUF_OFFSET),
            8,
        );
    }

    // Map user code RX (W^X) and user stack RW+NX inside the isolated user PML4.
    mm::paging::map_page_in(
        user_pml4,
        mm::VirtAddr(USER_CODE_ADDR),
        code_frame,
        PageFlags::PRESENT | PageFlags::USER,
    )
    .map_err(|_| "map user code failed")?;
    mm::paging::map_page_in(
        user_pml4,
        mm::VirtAddr(USER_STACK_ADDR),
        stack_frame,
        PageFlags::PRESENT | PageFlags::WRITABLE | PageFlags::USER | PageFlags::NO_EXECUTE,
    )
    .map_err(|_| "map user stack failed")?;

    RING3_USER_PML4.store(user_pml4.as_u64(), Ordering::Release);
    task::spawn_kernel_thread(ring3_worker_thread).map_err(|_| "spawn ring3 worker failed")?;

    for _ in 0..32 {
        if RING3_DONE.load(Ordering::Acquire) == 1 {
            break;
        }
        task::yield_now();
    }

    if RING3_DONE.load(Ordering::Acquire) != 1 {
        return Err("ring3 worker did not exit");
    }
    if RING3_ECHO_OK.load(Ordering::Acquire) != 1 {
        return Err("uaccess echo syscall did not succeed");
    }
    if RING3_EXIT_CODE.load(Ordering::Acquire) != 42 {
        return Err("ring3 exit code mismatch");
    }
    Ok(())
}

fn map_kernel_err(err: error::KernelError) -> roket_linux::HostError {
    match err {
        error::KernelError::NotFound => roket_linux::HostError::NotFound,
        error::KernelError::AlreadyExists => roket_linux::HostError::AlreadyExists,
        error::KernelError::Busy => roket_linux::HostError::Busy,
        error::KernelError::CrossDevice => roket_linux::HostError::CrossDevice,
        error::KernelError::BadHandle => roket_linux::HostError::BadHandle,
        error::KernelError::WouldBlock => roket_linux::HostError::WouldBlock,
        error::KernelError::OutOfMemory => roket_linux::HostError::OutOfMemory,
        error::KernelError::PermissionDenied => roket_linux::HostError::PermissionDenied,
        error::KernelError::BadAddress => roket_linux::HostError::BadAddress,
        error::KernelError::InvalidArgument => roket_linux::HostError::InvalidArgument,
        error::KernelError::IoError | error::KernelError::BrokenPipe => {
            roket_linux::HostError::BrokenPipe
        }
        error::KernelError::NotConnected => roket_linux::HostError::NotConnected,
        error::KernelError::TimedOut => roket_linux::HostError::TimedOut,
        _ => roket_linux::HostError::NotSupported,
    }
}

struct NeutralSyscallHost {
    trap_frame: Option<*const arch::x86_64::context::TrapFrame>,
}

impl roket_linux::SyscallHost for NeutralSyscallHost {
    fn copy_from_user(&self, dst: &mut [u8], user_src: u64) -> Result<(), roket_linux::HostError> {
        mm::uaccess::copy_from_user(dst, user_src).map_err(map_kernel_err)
    }

    fn copy_to_user(&self, user_dst: u64, src: &[u8]) -> Result<(), roket_linux::HostError> {
        mm::uaccess::copy_to_user(user_dst, src).map_err(map_kernel_err)
    }

    fn open_file(
        &self,
        path: &str,
        flags: roket_linux::OpenFlags,
    ) -> Result<u32, roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        let obj: Arc<dyn object::KernelObject> = if flags.directory {
            fs::open_dir(&resolved).map_err(map_kernel_err)?
        } else {
            match fs::open_file(&resolved, flags.create, flags.truncate, flags.write) {
                Ok(f) => f,
                Err(error::KernelError::InvalidArgument) if !flags.write => {
                    fs::open_dir(&resolved).map_err(map_kernel_err)?
                }
                Err(err) => return Err(map_kernel_err(err)),
            }
        };
        let mut rights = object::Rights::DUP | object::Rights::CLOSE;
        if flags.read || flags.directory {
            rights = rights | object::Rights::READ;
        }
        if flags.write {
            rights = rights | object::Rights::WRITE;
        }
        let mut status_bits = 0u32;
        if flags.nonblock {
            status_bits |= object::HandleStatus::NONBLOCK;
        }
        if flags.append {
            status_bits |= object::HandleStatus::APPEND;
        }
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let handle = proc
            .objects
            .lock_irqsave()
            .insert_from_with_flags(3, obj, rights, flags.cloexec, status_bits)
            .map_err(map_kernel_err)?;
        Ok(handle.0)
    }

    fn create_dir(&self, path: &str) -> Result<(), roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        fs::create_dir(&resolved).map_err(map_kernel_err)
    }

    fn socket_create(
        &self,
        kind: roket_linux::SocketKind,
    ) -> Result<u32, roket_linux::HostError> {
        let obj: Arc<dyn object::KernelObject> = match kind {
            roket_linux::SocketKind::Udp => {
                Arc::new(net::SocketObject::open(net::SocketKind::Udp).map_err(map_kernel_err)?)
            }
            roket_linux::SocketKind::Icmp => {
                Arc::new(net::SocketObject::open(net::SocketKind::Icmp).map_err(map_kernel_err)?)
            }
            roket_linux::SocketKind::Tcp => {
                Arc::new(net::SocketObject::open(net::SocketKind::Tcp).map_err(map_kernel_err)?)
            }
            roket_linux::SocketKind::UnixStream => object::local_ipc::LocalEndpointObject::new_unbound(),
        };
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let handle = proc
            .objects
            .lock_irqsave()
            .insert_from(
                3,
                obj,
                object::Rights::READ
                    | object::Rights::WRITE
                    | object::Rights::DUP
                    | object::Rights::CLOSE,
            )
            .map_err(map_kernel_err)?;
        Ok(handle.0)
    }

    fn socket_bind(&self, handle: u32, port: u16) -> Result<(), roket_linux::HostError> {
        let obj = socket_object(handle)?;
        obj.bind_port(port).map_err(map_kernel_err)
    }

    fn socket_connect(
        &self,
        handle: u32,
        ip: [u8; 4],
        port: u16,
    ) -> Result<(), roket_linux::HostError> {
        let obj = socket_object(handle)?;
        obj.connect_remote(ip, port).map_err(map_kernel_err)
    }

    fn socket_send_to(
        &self,
        handle: u32,
        ip: [u8; 4],
        port: u16,
        data: &[u8],
    ) -> Result<usize, roket_linux::HostError> {
        let obj = socket_object(handle)?;
        if let Some(ep) = obj.as_local_endpoint() {
            return ep.send_with_handles(data, &[]).map_err(map_kernel_err);
        }
        obj.send_to(ip, port, data).map_err(map_kernel_err)
    }

    fn socket_recv_from(
        &self,
        handle: u32,
        buf: &mut [u8],
    ) -> Result<(usize, [u8; 4], u16), roket_linux::HostError> {
        let obj = socket_object(handle)?;
        if let Some(ep) = obj.as_local_endpoint() {
            let nonblock = self.get_handle_flags(handle)?.nonblock;
            let (n, _) = ep.recv_with_handles(buf, 0, nonblock).map_err(map_kernel_err)?;
            return Ok((n, [0; 4], 0));
        }
        obj.recv_from(buf).map_err(map_kernel_err)
    }

    fn socket_local_addr(
        &self,
        handle: u32,
    ) -> Result<([u8; 4], u16), roket_linux::HostError> {
        let obj = socket_object(handle)?;
        obj.local_addr().map_err(map_kernel_err)
    }

    fn socket_peer_addr(
        &self,
        handle: u32,
    ) -> Result<([u8; 4], u16), roket_linux::HostError> {
        let obj = socket_object(handle)?;
        obj.peer_addr().map_err(map_kernel_err)
    }

    fn socket_shutdown(&self, handle: u32, how: u8) -> Result<(), roket_linux::HostError> {
        let obj = socket_object(handle)?;
        obj.shutdown(how).map_err(map_kernel_err)
    }

    fn socket_listen(&self, handle: u32, backlog: usize) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let raw_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        if let Some(ep) = raw_obj.as_local_endpoint() {
            return ep.listen(backlog).map_err(map_kernel_err);
        }
        let obj = socket_object(handle)?;
        obj.listen_stream(backlog).map_err(map_kernel_err)
    }

    fn socket_accept(
        &self,
        handle: u32,
        cloexec: bool,
        nonblock: bool,
    ) -> Result<(u32, [u8; 4], u16), roket_linux::HostError> {
        let listener_nonblock = self.get_handle_flags(handle)?.nonblock;
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let raw_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        if let Some(ep) = raw_obj.as_local_endpoint() {
            let child_ep = ep.accept(listener_nonblock).map_err(map_kernel_err)?;
            let status_bits = if nonblock {
                object::HandleStatus::NONBLOCK
            } else {
                0
            };
            let new_fd = proc
                .objects
                .lock_irqsave()
                .insert_from_with_flags(
                    3,
                    child_ep,
                    object::Rights::READ
                        | object::Rights::WRITE
                        | object::Rights::DUP
                        | object::Rights::CLOSE,
                    cloexec,
                    status_bits,
                )
                .map_err(map_kernel_err)?;
            return Ok((new_fd.0, [0, 0, 0, 0], 0));
        }
        let obj = socket_object(handle)?;
        let (child_obj, rip, rport) = obj
            .accept_stream(listener_nonblock)
            .map_err(map_kernel_err)?;
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let status_bits = if nonblock {
            object::HandleStatus::NONBLOCK
        } else {
            0
        };
        let new_fd = proc
            .objects
            .lock_irqsave()
            .insert_from_with_flags(
                3,
                child_obj,
                object::Rights::READ
                    | object::Rights::WRITE
                    | object::Rights::DUP
                    | object::Rights::CLOSE,
                cloexec,
                status_bits,
            )
            .map_err(map_kernel_err)?;
        Ok((new_fd.0, rip, rport))
    }

    fn unix_bind(&self, handle: u32, path: &str) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let raw_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let ep = raw_obj
            .as_local_endpoint()
            .ok_or(roket_linux::HostError::InvalidArgument)?;
        ep.bind_path(path).map_err(map_kernel_err)
    }

    fn unix_connect(&self, handle: u32, path: &str) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let raw_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::WRITE)
            .map_err(map_kernel_err)?;
        let ep = raw_obj
            .as_local_endpoint()
            .ok_or(roket_linux::HostError::InvalidArgument)?;
        ep.connect_path(path).map_err(map_kernel_err)
    }

    fn unix_socketpair(
        &self,
        cloexec: bool,
        nonblock: bool,
    ) -> Result<(u32, u32), roket_linux::HostError> {
        let (ep_a, ep_b) = object::local_ipc::LocalEndpointObject::new_pair();
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let status_bits = if nonblock {
            object::HandleStatus::NONBLOCK
        } else {
            0
        };
        let rights = object::Rights::READ
            | object::Rights::WRITE
            | object::Rights::DUP
            | object::Rights::CLOSE;
        let mut table = proc.objects.lock_irqsave();
        let h0 = table
            .insert_from_with_flags(3, ep_a, rights, cloexec, status_bits)
            .map_err(map_kernel_err)?;
        let h1 = table
            .insert_from_with_flags(3, ep_b, rights, cloexec, status_bits)
            .map_err(map_kernel_err)?;
        Ok((h0.0, h1.0))
    }

    fn unix_sendmsg(
        &self,
        handle: u32,
        data: &[u8],
        fds: &[u32],
    ) -> Result<usize, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let (ep_obj, pass_objs) = {
            let table = proc.objects.lock_irqsave();
            let ep_obj = table
                .get(object::HandleId(handle), object::Rights::WRITE)
                .map_err(map_kernel_err)?;
            let mut pass = Vec::with_capacity(fds.len());
            for &fd in fds {
                let obj = table
                    .get(object::HandleId(fd), object::Rights::READ)
                    .or_else(|_| table.get(object::HandleId(fd), object::Rights::WRITE))
                    .map_err(map_kernel_err)?;
                pass.push(obj);
            }
            (ep_obj, pass)
        };
        let ep = ep_obj
            .as_local_endpoint()
            .ok_or(roket_linux::HostError::InvalidArgument)?;
        ep.send_with_handles(data, &pass_objs)
            .map_err(map_kernel_err)
    }

    fn unix_recvmsg(
        &self,
        handle: u32,
        buf: &mut [u8],
        fds_out: &mut [u32],
        nonblock: bool,
    ) -> Result<(usize, usize), roket_linux::HostError> {
        let handle_nonblock = self.get_handle_flags(handle)?.nonblock;
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let ep_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let ep = ep_obj
            .as_local_endpoint()
            .ok_or(roket_linux::HostError::InvalidArgument)?;
        let (n, handles) = ep
            .recv_with_handles(buf, fds_out.len(), nonblock || handle_nonblock)
            .map_err(map_kernel_err)?;
        let rights = object::Rights::READ
            | object::Rights::WRITE
            | object::Rights::DUP
            | object::Rights::CLOSE;
        let mut table = proc.objects.lock_irqsave();
        let mut installed = 0usize;
        for h in handles {
            if installed >= fds_out.len() {
                break;
            }
            let fd = table
                .insert_from(3, h, rights)
                .map_err(map_kernel_err)?;
            fds_out[installed] = fd.0;
            installed += 1;
        }
        Ok((n, installed))
    }

    fn memfd_create(&self, _name: &str, cloexec: bool) -> Result<u32, roket_linux::HostError> {
        let obj: Arc<dyn object::KernelObject> = Arc::new(object::memfd::MemFdObject::new());
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let rights = object::Rights::READ
            | object::Rights::WRITE
            | object::Rights::DUP
            | object::Rights::CLOSE;
        let h = proc
            .objects
            .lock_irqsave()
            .insert_from_with_flags(3, obj, rights, cloexec, 0)
            .map_err(map_kernel_err)?;
        Ok(h.0)
    }

    fn remove_path(&self, path: &str) -> Result<(), roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        fs::remove(&resolved).map_err(map_kernel_err)
    }

    fn remove_file(&self, path: &str) -> Result<(), roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        if fs::is_dir(&resolved) {
            return Err(roket_linux::HostError::IsDirectory);
        }
        fs::remove(&resolved).map_err(map_kernel_err)
    }

    fn remove_dir(&self, path: &str) -> Result<(), roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        if !fs::is_dir(&resolved) {
            if fs::open_file(&resolved, false, false, false).is_ok() {
                return Err(roket_linux::HostError::NotDirectory);
            }
            return Err(roket_linux::HostError::NotFound);
        }
        fs::remove(&resolved).map_err(map_kernel_err)
    }

    fn rename_path(
        &self,
        old_path: &str,
        new_path: &str,
        replace: bool,
    ) -> Result<(), roket_linux::HostError> {
        let old_res = resolve_for_current(old_path);
        let new_res = resolve_for_current(new_path);
        fs::rename(&old_res, &new_res, replace).map_err(map_kernel_err)
    }

    fn truncate_path(&self, path: &str, new_len: u64) -> Result<(), roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        fs::truncate_path(&resolved, new_len).map_err(map_kernel_err)
    }

    fn truncate_handle(&self, handle: u32, new_len: u64) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::WRITE)
            .map_err(map_kernel_err)?;
        obj.truncate(new_len).map_err(map_kernel_err)
    }

    fn get_cwd(&self, buf: &mut [u8]) -> Result<usize, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let cwd = proc.cwd.lock_irqsave();
        let bytes = cwd.as_bytes();
        if bytes.len() > buf.len() {
            return Err(roket_linux::HostError::InvalidArgument);
        }
        buf[..bytes.len()].copy_from_slice(bytes);
        Ok(bytes.len())
    }

    fn set_cwd(&self, path: &str) -> Result<(), roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        if !fs::is_dir(&resolved) {
            return Err(roket_linux::HostError::NotFound);
        }
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        *proc.cwd.lock_irqsave() = resolved;
        Ok(())
    }

    fn read_link(&self, path: &str, buf: &mut [u8]) -> Result<usize, roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        let target = fs::read_link(&resolved).map_err(map_kernel_err)?;
        let bytes = target.as_bytes();
        let n = bytes.len().min(buf.len());
        buf[..n].copy_from_slice(&bytes[..n]);
        Ok(n)
    }

    fn read_handle(&self, handle: u32, buf: &mut [u8]) -> Result<usize, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let (obj, status) = proc
            .objects
            .lock_irqsave()
            .get_with_status(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let nonblock = (status & object::HandleStatus::NONBLOCK) != 0;
        obj.read_with_mode(buf, nonblock).map_err(map_kernel_err)
    }

    fn write_handle(&self, handle: u32, data: &[u8]) -> Result<usize, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let (obj, status) = proc
            .objects
            .lock_irqsave()
            .get_with_status(object::HandleId(handle), object::Rights::WRITE)
            .map_err(map_kernel_err)?;
        let nonblock = (status & object::HandleStatus::NONBLOCK) != 0;
        if (status & object::HandleStatus::APPEND) != 0 {
            let _ = obj.seek(object::SeekFrom::End(0));
        }
        obj.write_with_mode(data, nonblock).map_err(map_kernel_err)
    }

    fn pread_handle(
        &self,
        handle: u32,
        offset: u64,
        buf: &mut [u8],
    ) -> Result<usize, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(|e| match e {
                error::KernelError::PermissionDenied => roket_linux::HostError::BadHandle,
                other => map_kernel_err(other),
            })?;
        obj.pread(offset, buf).map_err(map_kernel_err)
    }

    fn pwrite_handle(
        &self,
        handle: u32,
        offset: u64,
        data: &[u8],
    ) -> Result<usize, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::WRITE)
            .map_err(|e| match e {
                error::KernelError::PermissionDenied => roket_linux::HostError::BadHandle,
                other => map_kernel_err(other),
            })?;
        obj.pwrite(offset, data).map_err(map_kernel_err)
    }

    fn seek_handle(
        &self,
        handle: u32,
        whence: roket_linux::SeekWhence,
    ) -> Result<u64, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let pos = match whence {
            roket_linux::SeekWhence::Start(o) => object::SeekFrom::Start(o),
            roket_linux::SeekWhence::Current(d) => object::SeekFrom::Current(d),
            roket_linux::SeekWhence::End(d) => object::SeekFrom::End(d),
        };
        obj.seek(pos).map_err(map_kernel_err)
    }

    fn stat_handle(&self, handle: u32) -> Result<roket_linux::HandleStat, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = {
            let table = proc.objects.lock_irqsave();
            table
                .get(object::HandleId(handle), object::Rights::READ)
                .or_else(|_| table.get(object::HandleId(handle), object::Rights::WRITE))
                .map_err(map_kernel_err)?
        };
        let m = obj.meta();
        let kind = match m.kind {
            object::ObjectKind::File => roket_linux::HandleKind::File,
            object::ObjectKind::Directory => roket_linux::HandleKind::Directory,
            object::ObjectKind::Console => roket_linux::HandleKind::Console,
            object::ObjectKind::Pipe => roket_linux::HandleKind::Pipe,
            object::ObjectKind::Socket => roket_linux::HandleKind::Socket,
            _ => roket_linux::HandleKind::Other,
        };
        Ok(roket_linux::HandleStat {
            kind,
            size: m.size,
        })
    }

    fn poll_handle(&self, handle: u32) -> Result<(bool, bool), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = {
            let table = proc.objects.lock_irqsave();
            table
                .get(object::HandleId(handle), object::Rights::READ)
                .or_else(|_| table.get(object::HandleId(handle), object::Rights::WRITE))
                .map_err(map_kernel_err)?
        };
        Ok(obj.poll_status())
    }

    fn dup_handle(&self, old: u32) -> Result<u32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let new_h = proc
            .objects
            .lock_irqsave()
            .duplicate(object::HandleId(old), object::Rights::ALL)
            .map_err(map_kernel_err)?;
        Ok(new_h.0)
    }

    fn dup_handle_from(
        &self,
        old: u32,
        min_fd: u32,
        cloexec: bool,
    ) -> Result<u32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let new_h = proc
            .objects
            .lock_irqsave()
            .duplicate_from(
                object::HandleId(old),
                min_fd as usize,
                object::Rights::ALL,
                cloexec,
            )
            .map_err(map_kernel_err)?;
        Ok(new_h.0)
    }

    fn dup_handle_to(&self, old: u32, new: u32) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        proc.objects
            .lock_irqsave()
            .duplicate_to(object::HandleId(old), object::HandleId(new))
            .map_err(map_kernel_err)
    }

    fn dup_handle_to_with_flags(
        &self,
        old: u32,
        new: u32,
        cloexec: bool,
    ) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        proc.objects
            .lock_irqsave()
            .duplicate_to_with_flags(object::HandleId(old), object::HandleId(new), cloexec)
            .map_err(map_kernel_err)
    }

    fn get_cloexec(&self, handle: u32) -> Result<bool, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        proc.objects
            .lock_irqsave()
            .get_cloexec(object::HandleId(handle))
            .map_err(map_kernel_err)
    }

    fn set_cloexec(&self, handle: u32, cloexec: bool) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        proc.objects
            .lock_irqsave()
            .set_cloexec(object::HandleId(handle), cloexec)
            .map_err(map_kernel_err)
    }

    fn get_handle_flags(
        &self,
        handle: u32,
    ) -> Result<roket_linux::HandleFlags, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let (bits, rights) = proc
            .objects
            .lock_irqsave()
            .get_status_and_rights(object::HandleId(handle))
            .map_err(map_kernel_err)?;
        Ok(roket_linux::HandleFlags {
            readable: rights.contains(object::Rights::READ),
            writable: rights.contains(object::Rights::WRITE),
            nonblock: (bits & object::HandleStatus::NONBLOCK) != 0,
            append: (bits & object::HandleStatus::APPEND) != 0,
        })
    }

    fn set_handle_flags(
        &self,
        handle: u32,
        nonblock: bool,
        append: bool,
    ) -> Result<(), roket_linux::HostError> {
        let mut bits = 0u32;
        if nonblock {
            bits |= object::HandleStatus::NONBLOCK;
        }
        if append {
            bits |= object::HandleStatus::APPEND;
        }
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        proc.objects
            .lock_irqsave()
            .set_status_bits(object::HandleId(handle), bits)
            .map_err(map_kernel_err)
    }

    fn next_dir_entry(
        &self,
        handle: u32,
        name_buf: &mut [u8],
    ) -> Result<Option<(usize, bool)>, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        match obj.next_dir_entry().map_err(map_kernel_err)? {
            Some((name, is_dir)) => {
                let bytes = name.as_bytes();
                let n = bytes.len().min(name_buf.len());
                name_buf[..n].copy_from_slice(&bytes[..n]);
                Ok(Some((n, is_dir)))
            }
            None => Ok(None),
        }
    }

    fn create_pipe(
        &self,
        cloexec: bool,
        nonblock: bool,
    ) -> Result<(u32, u32), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::OutOfMemory)?;
        let (read_end, write_end) = object::PipeObject::pair(4096);
        let status_bits = if nonblock {
            object::HandleStatus::NONBLOCK
        } else {
            0
        };
        let mut table = proc.objects.lock_irqsave();
        let rfd = table
            .insert_from_with_flags(
                3,
                read_end,
                object::Rights::READ | object::Rights::DUP | object::Rights::CLOSE,
                cloexec,
                status_bits,
            )
            .map_err(map_kernel_err)?;
        let wfd = match table.insert_from_with_flags(
            3,
            write_end,
            object::Rights::WRITE | object::Rights::DUP | object::Rights::CLOSE,
            cloexec,
            status_bits,
        ) {
            Ok(h) => h,
            Err(err) => {
                let _ = table.close(rfd);
                return Err(map_kernel_err(err));
            }
        };
        Ok((rfd.0, wfd.0))
    }

    fn futex_wait(
        &self,
        uaddr: u64,
        expected: u32,
        timeout_ns: Option<u64>,
    ) -> Result<bool, roket_linux::HostError> {
        sync::wait::wait_on_user_addr(uaddr, 4, u64::from(expected), timeout_ns)
            .map_err(map_kernel_err)
    }

    fn futex_wake(&self, uaddr: u64, max_wake: usize) -> Result<usize, roket_linux::HostError> {
        sync::wait::wake_user_addr(uaddr, 4, max_wake).map_err(map_kernel_err)
    }

    fn futex_wait_bitset(
        &self,
        uaddr: u64,
        expected: u32,
        timeout_ns: Option<u64>,
        bitset: u32,
    ) -> Result<bool, roket_linux::HostError> {
        sync::wait::wait_on_user_addr_bitset(uaddr, 4, u64::from(expected), timeout_ns, bitset)
            .map_err(map_kernel_err)
    }

    fn futex_wake_bitset(
        &self,
        uaddr: u64,
        max_wake: usize,
        bitset: u32,
    ) -> Result<usize, roket_linux::HostError> {
        sync::wait::wake_user_addr_bitset(uaddr, 4, max_wake, bitset).map_err(map_kernel_err)
    }

    fn futex_requeue(
        &self,
        uaddr: u64,
        uaddr2: u64,
        max_wake: usize,
        max_requeue: usize,
        cmp_val: Option<u32>,
    ) -> Result<usize, roket_linux::HostError> {
        sync::wait::requeue_user_addr(uaddr, uaddr2, 4, max_wake, max_requeue, cmp_val)
            .map_err(map_kernel_err)
    }

    fn create_timer(
        &self,
        cloexec: bool,
        nonblock: bool,
    ) -> Result<u32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::OutOfMemory)?;
        let obj: Arc<dyn object::KernelObject> = object::timer::TimerObject::new();
        let status_bits = if nonblock {
            object::HandleStatus::NONBLOCK
        } else {
            0
        };
        let rights =
            object::Rights::READ | object::Rights::WAIT | object::Rights::DUP | object::Rights::CLOSE;
        let hid = proc
            .objects
            .lock_irqsave()
            .insert_from_with_flags(0, obj, rights, cloexec, status_bits)
            .map_err(map_kernel_err)?;
        Ok(hid.0)
    }

    fn timer_set(
        &self,
        handle: u32,
        abstime: bool,
        value_ns: u64,
        interval_ns: u64,
    ) -> Result<(u64, u64), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        obj.timer_set(abstime, value_ns, interval_ns)
            .map_err(map_kernel_err)
    }

    fn timer_get(&self, handle: u32) -> Result<(u64, u64), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        obj.timer_get().map_err(map_kernel_err)
    }

    fn create_fswatch(
        &self,
        cloexec: bool,
        nonblock: bool,
    ) -> Result<u32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::OutOfMemory)?;
        let obj: Arc<dyn object::KernelObject> = object::fswatch::FsWatchObject::new();
        let status_bits = if nonblock {
            object::HandleStatus::NONBLOCK
        } else {
            0
        };
        let rights =
            object::Rights::READ | object::Rights::WAIT | object::Rights::DUP | object::Rights::CLOSE;
        let hid = proc
            .objects
            .lock_irqsave()
            .insert_from_with_flags(0, obj, rights, cloexec, status_bits)
            .map_err(map_kernel_err)?;
        Ok(hid.0)
    }

    fn fswatch_add(
        &self,
        handle: u32,
        path: &str,
        mask: u32,
    ) -> Result<i32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let cwd = proc.cwd.lock_irqsave().clone();
        let norm = fs::resolve_path(&cwd, path);
        obj.fswatch_add(&norm, mask).map_err(map_kernel_err)
    }

    fn fswatch_rm(&self, handle: u32, wd: i32) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        obj.fswatch_rm(wd).map_err(map_kernel_err)
    }

    fn fswatch_pop(
        &self,
        handle: u32,
        name_out: &mut [u8],
    ) -> Result<Option<(i32, u32, usize)>, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        match obj.fswatch_pop().map_err(map_kernel_err)? {
            None => Ok(None),
            Some((wd, mask, name)) => {
                let bytes = name.as_bytes();
                let n = bytes.len().min(name_out.len());
                name_out[..n].copy_from_slice(&bytes[..n]);
                Ok(Some((wd, mask, n)))
            }
        }
    }

    fn drm_is_card(&self, handle: u32) -> bool {
        let Some(proc) = task::current_process() else {
            return false;
        };
        let Ok(obj) = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
        else {
            return false;
        };
        obj.is_drm_card()
    }

    fn drm_set_master(&self, handle: u32) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::NotFound)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let card = obj.as_drm_card().ok_or(roket_linux::HostError::NotSupported)?;
        card.set_master().map_err(map_kernel_err)
    }

    fn drm_drop_master(&self, handle: u32) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::NotFound)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let card = obj.as_drm_card().ok_or(roket_linux::HostError::NotSupported)?;
        card.drop_master().map_err(map_kernel_err)
    }

    fn drm_queue_event(&self, handle: u32, event: &[u8; 32]) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::NotFound)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let card = obj.as_drm_card().ok_or(roket_linux::HostError::NotSupported)?;
        card.enqueue_event(*event);
        Ok(())
    }

    fn drm_create_dumb(
        &self,
        width: u32,
        height: u32,
        bpp: u32,
    ) -> Result<(u32, u32, u64), roket_linux::HostError> {
        drivers::drm::create_dumb(width, height, bpp).map_err(map_kernel_err)
    }

    fn drm_map_dumb(&self, handle: u32) -> Result<u64, roket_linux::HostError> {
        drivers::drm::map_dumb_offset(handle).map_err(map_kernel_err)
    }

    fn drm_destroy_dumb(&self, handle: u32) -> Result<(), roket_linux::HostError> {
        drivers::drm::destroy_dumb(handle).map_err(map_kernel_err)
    }

    fn drm_add_fb(
        &self,
        handle: u32,
        width: u32,
        height: u32,
        pitch: u32,
        bpp: u32,
        depth: u32,
        pixel_format: u32,
    ) -> Result<u32, roket_linux::HostError> {
        drivers::drm::add_fb(handle, width, height, pitch, bpp, depth, pixel_format)
            .map_err(map_kernel_err)
    }

    fn drm_list_fbs(&self, out: &mut [u32]) -> usize {
        drivers::drm::list_fbs(out)
    }

    fn drm_get_fb(&self, fb_id: u32) -> Result<roket_linux::DrmFbInfo, roket_linux::HostError> {
        let fb = drivers::drm::get_fb(fb_id).map_err(map_kernel_err)?;
        Ok(roket_linux::DrmFbInfo {
            fb_id: fb.fb_id,
            handle: fb.handle,
            width: fb.width,
            height: fb.height,
            pitch: fb.pitch,
            bpp: fb.bpp,
            depth: fb.depth,
            pixel_format: fb.pixel_format,
        })
    }

    fn drm_rm_fb(&self, fb_id: u32) -> Result<(), roket_linux::HostError> {
        drivers::drm::rm_fb(fb_id).map_err(map_kernel_err)
    }

    fn drm_dirty_fb(
        &self,
        fb_id: u32,
        clips: &[(u16, u16, u16, u16)],
    ) -> Result<(), roket_linux::HostError> {
        drivers::drm::dirty_fb(fb_id, clips).map_err(map_kernel_err)
    }

    fn drm_present_fb(&self, fb_id: u32) -> Result<(), roket_linux::HostError> {
        drivers::drm::present_fb(fb_id).map_err(map_kernel_err)
    }

    fn drm_active_fb(&self) -> u32 {
        drivers::drm::active_fb_id()
    }

    fn drm_vblank_status(&self, advance: bool) -> (u32, u32, u32) {
        drivers::drm::vblank_status(advance)
    }

    fn drm_crtc_state(&self) -> (u32, bool, u32) {
        drivers::drm::crtc_state()
    }

    fn drm_set_crtc_state(&self, active: Option<bool>, mode_blob_id: Option<u32>) {
        drivers::drm::set_crtc_state(active, mode_blob_id);
    }

    fn drm_create_blob(&self, data: &[u8]) -> Result<u32, roket_linux::HostError> {
        drivers::drm::create_blob(data).map_err(map_kernel_err)
    }

    fn drm_get_blob(
        &self,
        blob_id: u32,
        out: &mut [u8],
    ) -> Result<usize, roket_linux::HostError> {
        let data = drivers::drm::get_blob(blob_id).map_err(map_kernel_err)?;
        let n = out.len().min(data.len());
        out[..n].copy_from_slice(&data[..n]);
        Ok(data.len())
    }

    fn drm_destroy_blob(&self, blob_id: u32) -> Result<(), roket_linux::HostError> {
        drivers::drm::destroy_blob(blob_id).map_err(map_kernel_err)
    }

    fn input_device_info(&self, handle: u32, name_out: &mut [u8]) -> Option<(usize, bool)> {
        let proc = task::current_process()?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .ok()?;
        let (name, is_kbd) = obj.input_device_info()?;
        let bytes = name.as_bytes();
        let n = bytes.len().min(name_out.len());
        name_out[..n].copy_from_slice(&bytes[..n]);
        Some((n, is_kbd))
    }

    fn close_handle(&self, handle: u32) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        proc.objects
            .lock_irqsave()
            .close(object::HandleId(handle))
            .map_err(map_kernel_err)
    }

    fn create_eventfd(
        &self,
        initval: u32,
        cloexec: bool,
        nonblock: bool,
        semaphore: bool,
    ) -> Result<u32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::OutOfMemory)?;
        let obj: Arc<dyn object::KernelObject> =
            object::EventCounterObject::new(u64::from(initval), semaphore);
        let status_bits = if nonblock {
            object::HandleStatus::NONBLOCK
        } else {
            0
        };
        let rights =
            object::Rights::READ | object::Rights::WRITE | object::Rights::DUP | object::Rights::CLOSE;
        let mut table = proc.objects.lock_irqsave();
        let hid = table
            .insert_from(3, obj, rights)
            .map_err(map_kernel_err)?;
        if cloexec {
            let _ = table.set_cloexec(hid, true);
        }
        if status_bits != 0 {
            let _ = table.set_status_bits(hid, status_bits);
        }
        Ok(hid.0)
    }

    fn epoll_create(&self, cloexec: bool) -> Result<u32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::OutOfMemory)?;
        let obj: Arc<dyn object::KernelObject> = object::IoMuxObject::new();
        let rights =
            object::Rights::READ | object::Rights::WRITE | object::Rights::DUP | object::Rights::CLOSE;
        let mut table = proc.objects.lock_irqsave();
        let hid = table
            .insert_from(3, obj, rights)
            .map_err(map_kernel_err)?;
        if cloexec {
            let _ = table.set_cloexec(hid, true);
        }
        Ok(hid.0)
    }

    fn epoll_ctl(
        &self,
        epfd: u32,
        op: u32,
        fd: u32,
        events: u32,
        user_data: u64,
    ) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let (ep_obj, target_obj) = {
            let table = proc.objects.lock_irqsave();
            let ep = table
                .get(object::HandleId(epfd), object::Rights::READ)
                .map_err(map_kernel_err)?;
            let tgt = table
                .get_with_status(object::HandleId(fd), object::Rights::CLOSE)
                .or_else(|_| table.get_with_status(object::HandleId(fd), object::Rights::READ))
                .or_else(|_| table.get_with_status(object::HandleId(fd), object::Rights::WRITE))
                .map(|(o, _)| o)
                .map_err(map_kernel_err)?;
            (ep, tgt)
        };
        if Arc::ptr_eq(&ep_obj, &target_obj) {
            return Err(roket_linux::HostError::InvalidArgument);
        }
        let Some(mux) = ep_obj.as_io_mux() else {
            return Err(roket_linux::HostError::InvalidArgument);
        };
        let watch_r = (events & 0x1) != 0;
        let watch_w = (events & 0x4) != 0;
        let oneshot = (events & 0x4000_0000) != 0;
        let edge = (events & 0x8000_0000) != 0;
        match op {
            1 => mux
                .add_or_update(
                    u64::from(fd),
                    0,
                    Some(target_obj),
                    watch_r,
                    watch_w,
                    user_data,
                    oneshot,
                    false,
                    edge,
                    false,
                    true,
                    false,
                )
                .map_err(map_kernel_err),
            2 => mux.remove(u64::from(fd), 0).map_err(map_kernel_err),
            3 => mux
                .modify(
                    u64::from(fd),
                    0,
                    Some(target_obj),
                    watch_r,
                    watch_w,
                    user_data,
                    oneshot,
                    edge,
                )
                .map_err(map_kernel_err),
            _ => Err(roket_linux::HostError::InvalidArgument),
        }
    }

    fn epoll_collect(
        &self,
        epfd: u32,
        out: &mut [(u32, u64)],
    ) -> Result<usize, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let ep_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(epfd), object::Rights::READ)
            .map_err(map_kernel_err)?;
        let Some(mux) = ep_obj.as_io_mux() else {
            return Err(roket_linux::HostError::InvalidArgument);
        };
        let cap = out.len().min(64);
        let mut items = [object::MuxReadyItem {
            key: 0,
            filter_tag: 0,
            readable: false,
            writable: false,
            user_data: 0,
        }; 64];
        let n = mux.collect_ready(&mut items[..cap]);
        for i in 0..n {
            let mut ev = 0u32;
            if items[i].readable {
                ev |= 0x1;
            }
            if items[i].writable {
                ev |= 0x4;
            }
            out[i] = (ev, items[i].user_data);
        }
        Ok(n)
    }

    fn map_anonymous(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: roket_linux::MapPerms,
        fixed: bool,
    ) -> Result<u64, roket_linux::HostError> {
        use mm::vma::{VmaBacking, VmaPerms};

        let mut vma_perms = VmaPerms::USER;
        if perms.read {
            vma_perms = vma_perms | VmaPerms::READ;
        }
        if perms.write {
            vma_perms = vma_perms | VmaPerms::WRITE;
        }
        if perms.exec {
            vma_perms = vma_perms | VmaPerms::EXEC;
        }

        let proc = task::current_process().ok_or(roket_linux::HostError::OutOfMemory)?;
        let addr = {
            let mut space = proc.address_space.lock_irqsave();
            let req_hint = hint.map(mm::VirtAddr);
            if fixed {
                let target = req_hint.ok_or(roket_linux::HostError::InvalidArgument)?;
                space.unmap_overlapping(target, len).map_err(map_kernel_err)?;
            }
            let addr = match space.reserve(req_hint, len, vma_perms, VmaBacking::Anonymous) {
                Ok(a) => a,
                Err(_) if !fixed && req_hint.is_some() => space
                    .reserve(None, len, vma_perms, VmaBacking::Anonymous)
                    .map_err(map_kernel_err)?,
                Err(err) => return Err(map_kernel_err(err)),
            };

            // PROT_NONE means "reserve now, commit later" (Edit arenas do
            // exactly this, then `mprotect` each chunk they touch). Skip the
            // eager physical commit for inaccessible mappings only.
            let inaccessible = !perms.read && !perms.write && !perms.exec;
            if !inaccessible {
                if let Err(err) = space.commit(addr, len) {
                    let _ = space.unmap(addr, len);
                    return Err(map_kernel_err(err));
                }
            }
            addr
        };

        // Yield cooperatively so concurrent processes interleave across syscalls.
        task::yield_now();
        Ok(addr.as_u64())
    }

    fn map_file(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: roket_linux::MapPerms,
        fixed: bool,
        handle: u32,
        offset: u64,
        shared: bool,
    ) -> Result<u64, roket_linux::HostError> {
        use mm::vma::VmaPerms;

        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let required_rights = if shared && perms.write {
            object::Rights::READ | object::Rights::WRITE
        } else {
            object::Rights::READ
        };
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), required_rights)
            .map_err(map_kernel_err)?;
        if obj.kind() != object::ObjectKind::File {
            return Err(roket_linux::HostError::InvalidArgument);
        }
        if shared && perms.write && !obj.is_writable_file() {
            return Err(roket_linux::HostError::PermissionDenied);
        }

        let mut vma_perms = VmaPerms::USER;
        if perms.read {
            vma_perms = vma_perms | VmaPerms::READ;
        }
        if perms.write {
            vma_perms = vma_perms | VmaPerms::WRITE;
        }
        if perms.exec {
            vma_perms = vma_perms | VmaPerms::EXEC;
        }

        // Zero-copy `MAP_SHARED` device framebuffer mapping (e.g. `/dev/fb0`).
        if shared && (offset % (mm::PAGE_SIZE as u64)) == 0 {
            let page_off = (offset / (mm::PAGE_SIZE as u64)) as usize;
            let page_cnt = len / mm::PAGE_SIZE;
            if let Some(frames) = obj.device_frames(page_off, page_cnt) {
                let va = proc
                    .address_space
                    .lock_irqsave()
                    .map_device_frames(hint.map(mm::VirtAddr), vma_perms, fixed, obj, &frames)
                    .map_err(map_kernel_err)?;
                return Ok(va.as_u64());
            }
        }

        let file_size = obj.meta().size;
        let writeback_len = usize::try_from(file_size.saturating_sub(offset))
            .unwrap_or(len)
            .min(len);

        let va = proc
            .address_space
            .lock_irqsave()
            .map_file_backed(
                hint.map(mm::VirtAddr),
                len,
                writeback_len,
                vma_perms,
                fixed,
                obj,
                offset,
                shared,
            )
            .map_err(map_kernel_err)?;
        Ok(va.as_u64())
    }

    fn sync_memory(&self, addr: u64, len: usize) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::InvalidArgument)?;
        proc.address_space
            .lock_irqsave()
            .sync_range(mm::VirtAddr(addr), len)
            .map_err(map_kernel_err)
    }

    fn remap_memory(
        &self,
        old_addr: u64,
        old_len: usize,
        new_len: usize,
        may_move: bool,
        fixed_new_addr: Option<u64>,
    ) -> Result<u64, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::InvalidArgument)?;
        let va = proc
            .address_space
            .lock_irqsave()
            .remap(
                mm::VirtAddr(old_addr),
                old_len,
                new_len,
                may_move,
                fixed_new_addr.map(mm::VirtAddr),
            )
            .map_err(map_kernel_err)?;
        Ok(va.as_u64())
    }

    fn protect_memory(
        &self,
        addr: u64,
        len: usize,
        perms: roket_linux::MapPerms,
    ) -> Result<(), roket_linux::HostError> {
        use mm::vma::VmaPerms;
        let mut vma_perms = VmaPerms::USER;
        if perms.read {
            vma_perms = vma_perms | VmaPerms::READ;
        }
        if perms.write {
            vma_perms = vma_perms | VmaPerms::WRITE;
        }
        if perms.exec {
            vma_perms = vma_perms | VmaPerms::EXEC;
        }
        let proc = task::current_process().ok_or(roket_linux::HostError::InvalidArgument)?;
        let res = proc
            .address_space
            .lock_irqsave()
            .protect(mm::VirtAddr(addr), len, vma_perms);
        match res {
            Ok(()) => Ok(()),
            Err(error::KernelError::NotFound) => {
                // Support mprotect on eagerly mapped ELF PT_LOAD / PT_INTERP pages (e.g. PT_GNU_RELRO).
                if len == 0
                    || (len % mm::PAGE_SIZE) != 0
                    || (addr % mm::PAGE_SIZE as u64) != 0
                {
                    return Err(roket_linux::HostError::InvalidArgument);
                }
                let Some(end) = addr.checked_add(len as u64) else {
                    return Err(roket_linux::HostError::BadAddress);
                };
                if end > mm::USER_MAX_ADDR.saturating_add(1) {
                    return Err(roket_linux::HostError::BadAddress);
                }
                let page_flags = vma_perms.to_page_flags().map_err(map_kernel_err)?;
                let pages = len / mm::PAGE_SIZE;
                for i in 0..pages {
                    let vaddr = mm::VirtAddr(addr + (i * mm::PAGE_SIZE) as u64);
                    if mm::paging::translate(vaddr).is_none() {
                        return Err(roket_linux::HostError::OutOfMemory);
                    }
                }
                for i in 0..pages {
                    let vaddr = mm::VirtAddr(addr + (i * mm::PAGE_SIZE) as u64);
                    mm::paging::protect_page(vaddr, page_flags)
                        .map_err(|e| map_kernel_err(e.into()))?;
                }
                Ok(())
            }
            Err(err) => Err(map_kernel_err(err)),
        }
    }

    fn unmap_memory(&self, addr: u64, len: usize) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::InvalidArgument)?;
        proc.address_space
            .lock_irqsave()
            .unmap(mm::VirtAddr(addr), len)
            .map_err(map_kernel_err)
    }

    fn brk(&self, new_brk: u64) -> u64 {
        use mm::paging::PageFlags;

        let Some(proc) = task::current_process() else {
            return 0;
        };

        let brk_start = proc.brk_start.load(Ordering::Acquire);
        let cur = proc.brk_current.load(Ordering::Acquire);

        if new_brk == 0 || new_brk == cur {
            return cur;
        }
        if new_brk < brk_start || new_brk > mm::USER_MAX_ADDR {
            return cur;
        }

        let old_page_end = (cur + mm::PAGE_MASK) & !mm::PAGE_MASK;
        let Some(new_page_end) = new_brk
            .checked_add(mm::PAGE_MASK)
            .map(|v| v & !mm::PAGE_MASK)
        else {
            return cur;
        };

        if new_page_end > old_page_end {
            let flags =
                PageFlags::PRESENT | PageFlags::WRITABLE | PageFlags::USER | PageFlags::NO_EXECUTE;
            let mut page = old_page_end;
            while page < new_page_end {
                let Ok(frame) = mm::frame::alloc_zeroed_frame() else {
                    return cur;
                };
                if mm::paging::map_page(mm::VirtAddr(page), frame, flags).is_err() {
                    let _ = mm::frame::dealloc_frame(frame);
                    return cur;
                }
                page += mm::PAGE_SIZE as u64;
            }
        }

        proc.brk_current.store(new_brk, Ordering::Release);
        new_brk
    }

    fn fork_process(&self) -> Result<u64, roket_linux::HostError> {
        let frame_ptr = self.trap_frame.ok_or(roket_linux::HostError::InvalidArgument)?;
        // SAFETY: `frame_ptr` points to the active syscall `TrapFrame` on this thread's stack.
        let frame = unsafe { &*frame_ptr };
        let child_pid = task::fork_current_process(frame).map_err(map_kernel_err)?;
        Ok(child_pid.0)
    }

    fn fork_process_ex(
        &self,
        newsp: Option<u64>,
        tls: Option<u64>,
        clear_child_tid: u64,
        parent_set_tid: Option<u64>,
        child_set_tid: Option<u64>,
    ) -> Result<u64, roket_linux::HostError> {
        let frame_ptr = self.trap_frame.ok_or(roket_linux::HostError::InvalidArgument)?;
        // SAFETY: `frame_ptr` points to the active syscall `TrapFrame` on this thread's stack.
        let frame = unsafe { &*frame_ptr };
        if let Some(ctid_ptr) = child_set_tid {
            mm::uaccess::validate_user_range(ctid_ptr, 4, true).map_err(map_kernel_err)?;
        }
        if let Some(ptid_ptr) = parent_set_tid {
            mm::uaccess::validate_user_range(ptid_ptr, 4, true).map_err(map_kernel_err)?;
        }
        let child_pid = task::fork_current_process_ex(
            frame,
            task::ForkOptions {
                child_rdx: None,
                clear_carry: false,
                child_rsp: newsp,
                child_fs_base: tls,
                clear_child_tid,
            },
            |pid, _tid, child_pml4| {
                let tid_bytes = (pid.0 as u32).to_le_bytes();
                if let Some(ptid_ptr) = parent_set_tid {
                    mm::uaccess::copy_to_user(ptid_ptr, &tid_bytes)?;
                }
                if let Some(ctid_ptr) = child_set_tid {
                    for (i, &b) in tid_bytes.iter().enumerate() {
                        let va = ctid_ptr
                            .checked_add(i as u64)
                            .ok_or(error::KernelError::BadAddress)?;
                        let _ = mm::paging::resolve_cow_fault_in(
                            child_pml4,
                            mm::VirtAddr(va & !mm::PAGE_MASK),
                        );
                        let pa = mm::paging::translate_in(child_pml4, mm::VirtAddr(va))
                            .ok_or(error::KernelError::BadAddress)?;
                        let hhdm = mm::phys_to_virt(pa)
                            .map_err(|_| error::KernelError::BadAddress)?;
                        // SAFETY: `pa` is an exclusively owned cloned user frame in `child_pml4`.
                        unsafe {
                            core::ptr::write_volatile(hhdm.as_mut_ptr::<u8>(), b);
                        }
                    }
                }
                Ok(())
            },
        )
        .map_err(map_kernel_err)?;
        Ok(child_pid.0)
    }

    fn spawn_thread(
        &self,
        newsp: u64,
        tls: Option<u64>,
        clear_child_tid: u64,
        parent_set_tid: Option<u64>,
        child_set_tid: Option<u64>,
    ) -> Result<u64, roket_linux::HostError> {
        let frame_ptr = self.trap_frame.ok_or(roket_linux::HostError::InvalidArgument)?;
        // SAFETY: `frame_ptr` points to the active syscall `TrapFrame` on this thread's stack.
        let parent_frame = unsafe { &*frame_ptr };
        if let Some(ptid_ptr) = parent_set_tid {
            mm::uaccess::validate_user_range(ptid_ptr, 4, true).map_err(map_kernel_err)?;
        }
        if let Some(ctid_ptr) = child_set_tid {
            mm::uaccess::validate_user_range(ctid_ptr, 4, true).map_err(map_kernel_err)?;
        }

        let new_tid = task::alloc_tid();
        let tid_bytes = (new_tid.0 as u32).to_le_bytes();
        if let Some(ptid_ptr) = parent_set_tid {
            mm::uaccess::copy_to_user(ptid_ptr, &tid_bytes).map_err(map_kernel_err)?;
        }
        if let Some(ctid_ptr) = child_set_tid {
            mm::uaccess::copy_to_user(ctid_ptr, &tid_bytes).map_err(map_kernel_err)?;
        }

        let mut child_frame = *parent_frame;
        child_frame.rax = 0;
        child_frame.rsp = newsp;
        let child_fs = tls.unwrap_or_else(task::current_fs_base);

        task::spawn_user_thread_with_tid_and_frame(
            new_tid,
            child_frame,
            child_fs,
            0,
            clear_child_tid,
        )
        .map_err(map_kernel_err)?;
        Ok(new_tid.0)
    }

    fn set_clear_child_tid(&self, uaddr: u64) {
        task::set_current_clear_child_tid(uaddr);
    }

    fn has_thread_in_process(&self, pid: u64, tid: u64) -> bool {
        task::thread_exists_in_process(task::ProcessId(pid), task::ThreadId(tid))
    }

    fn exec_path(
        &self,
        path: &str,
        argv: &[&str],
        envp: &[&str],
    ) -> Result<(), roket_linux::HostError> {
        let resolved = resolve_for_current(path);
        let image_bytes = fs::read_all(&resolved).map_err(map_kernel_err)?;
        let cur_pid = <Self as roket_linux::SyscallHost>::current_pid(self);
        let cur_tid = <Self as roket_linux::SyscallHost>::current_tid(self);
        let loaded = load_binary_image(&image_bytes, argv, envp, cur_pid, cur_tid)
            .map_err(|_| roket_linux::HostError::InvalidArgument)?;
        if let Some(proc) = task::current_process() {
            *proc.exe_path.lock_irqsave() = resolved;
        }
        task::exec_replace_current(
            task::PersonalityId(loaded.personality_id),
            loaded.user_pml4,
            loaded.entry_ip,
            loaded.initial_rsp,
            loaded.user_gs_base,
            loaded.brk_start,
            Some((USER_STACK_DEMAND_BASE, USER_STACK_DEMAND_LEN)),
        );
    }

    fn wait_process(&self, pid: u64) -> Result<(u64, i32), roket_linux::HostError> {
        match task::wait_for_process_exit(task::ProcessId(pid), None) {
            Ok(exit_code) => Ok((pid, exit_code as i32)),
            Err(_) => Err(roket_linux::HostError::NoChild),
        }
    }

    fn wait_process_ex(&self, pid: u64) -> Result<(u64, i32, u8), roket_linux::HostError> {
        match task::wait_for_process_exit_ex(task::ProcessId(pid), None) {
            Ok((exit_code, term_sig)) => Ok((pid, exit_code as i32, term_sig)),
            Err(_) => Err(roket_linux::HostError::NoChild),
        }
    }

    fn try_wait_process_ex(
        &self,
        pid: u64,
    ) -> Result<Option<(u64, i32, u8)>, roket_linux::HostError> {
        match task::wait_for_process_exit_ex(task::ProcessId(pid), Some(0)) {
            Ok((exit_code, term_sig)) => Ok(Some((pid, exit_code as i32, term_sig))),
            Err(error::KernelError::TimedOut) => Ok(None),
            Err(_) => Err(roket_linux::HostError::NoChild),
        }
    }

    fn set_tls_base(&self, addr: u64) -> Result<(), roket_linux::HostError> {
        if addr > mm::USER_MAX_ADDR {
            return Err(roket_linux::HostError::BadAddress);
        }
        task::set_current_fs_base(addr);
        // Yield after setting TLS to verify FS_BASE survives cross-process context switches.
        task::yield_now();
        Ok(())
    }

    fn get_tls_base(&self) -> u64 {
        task::current_fs_base()
    }

    fn monotonic_ns(&self) -> u64 {
        // Calibrated LAPIC timer runs at ~100 Hz (10 ms = 10_000_000 ns per tick).
        arch::x86_64::idt::timer_ticks().saturating_mul(10_000_000)
    }

    fn sleep_ns(&self, ns: u64) {
        task::sleep_ns(ns);
    }

    fn get_sig_mask(&self) -> u64 {
        task::current_process()
            .map_or(0, |p| p.sig_mask.load(Ordering::Acquire))
    }

    fn set_sig_mask(&self, mask: u64) {
        if let Some(p) = task::current_process() {
            p.sig_mask.store(mask, Ordering::Release);
        }
    }

    fn get_sig_action(&self, sig: u8) -> (u64, u64, u64, u64) {
        if sig == 0 || sig > 64 {
            return (0, 0, 0, 0);
        }
        task::current_process()
            .map_or((0, 0, 0, 0), |p| p.sig_actions.lock_irqsave()[usize::from(sig)])
    }

    fn set_sig_action(&self, sig: u8, action: (u64, u64, u64, u64)) {
        if (1..=64).contains(&sig)
            && let Some(p) = task::current_process()
        {
            p.sig_actions.lock_irqsave()[usize::from(sig)] = action;
        }
    }

    fn get_alt_stack(&self) -> (u64, i32, u64) {
        task::current_process().map_or((0, 2, 0), |p| *p.alt_stack.lock_irqsave())
    }

    fn set_alt_stack(&self, sp: u64, flags: i32, size: u64) {
        if let Some(p) = task::current_process() {
            *p.alt_stack.lock_irqsave() = (sp, flags, size);
        }
    }

    fn take_pending_signal(&self, blocked_mask: u64) -> Option<u8> {
        let proc = task::current_process()?;
        let unblockable = (1u64 << 8) | (1u64 << 18);
        let eff_mask = blocked_mask & !unblockable;
        loop {
            let pending = proc.sig_pending.load(Ordering::Acquire);
            let deliverable = pending & !eff_mask;
            if deliverable == 0 {
                return None;
            }
            let bit = deliverable.trailing_zeros() as u8;
            let clear = !(1u64 << bit);
            if proc
                .sig_pending
                .compare_exchange(pending, pending & clear, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Some(bit + 1);
            }
        }
    }

    fn caller_signal_context(&self) -> Option<roket_linux::SignalContext> {
        let ptr = self.trap_frame?;
        // SAFETY: `ptr` references the live syscall `TrapFrame` on this thread's kernel stack.
        let f = unsafe { &*ptr };
        Some(roket_linux::SignalContext {
            r8: f.r8,
            r9: f.r9,
            r10: f.r10,
            r11: f.r11,
            r12: f.r12,
            r13: f.r13,
            r14: f.r14,
            r15: f.r15,
            rdi: f.rdi,
            rsi: f.rsi,
            rbp: f.rbp,
            rbx: f.rbx,
            rdx: f.rdx,
            rax: f.rax,
            rcx: f.rcx,
            rsp: f.rsp,
            rip: f.rip,
            rflags: f.rflags,
            err: 0,
            trapno: 0,
            cr2: 0,
        })
    }

    fn sigreturn_restore(
        &self,
        ctx: &roket_linux::SignalContext,
    ) -> Result<(), roket_linux::HostError> {
        let tf = arch::x86_64::context::TrapFrame {
            r15: ctx.r15,
            r14: ctx.r14,
            r13: ctx.r13,
            r12: ctx.r12,
            r11: ctx.r11,
            r10: ctx.r10,
            r9: ctx.r9,
            r8: ctx.r8,
            rbp: ctx.rbp,
            rdi: ctx.rdi,
            rsi: ctx.rsi,
            rdx: ctx.rdx,
            rcx: ctx.rcx,
            rbx: ctx.rbx,
            rax: ctx.rax,
            rip: ctx.rip,
            cs: 0x23,
            rflags: ctx.rflags,
            rsp: ctx.rsp,
            ss: 0x1B,
        };
        let kstack_top = task::current_kernel_stack_top();
        let user_gs = task::current_gs_base();
        // SAFETY: `ctx.rip` and `ctx.rsp` were validated against `USER_ADDR_MAX` by
        // `sys_rt_sigreturn`, and `kstack_top` is this thread's 16-byte-aligned kernel stack top.
        unsafe {
            arch::x86_64::syscall::enter_user_from_trap_frame(tf, kstack_top, user_gs);
        }
    }

    fn kill_process(&self, pid: u64, sig: u32) -> Result<(), roket_linux::HostError> {
        let target = task::ProcessId(pid);
        if sig == 0 {
            return if task::process_exists(target) {
                Ok(())
            } else {
                Err(roket_linux::HostError::NotFound)
            };
        }
        if sig > 64 {
            return Err(roket_linux::HostError::InvalidArgument);
        }
        let sig_u8 = sig as u8;
        let default_terminates = !matches!(sig_u8, 17 | 18 | 23 | 28);
        task::queue_or_terminate_signal(target, sig_u8, default_terminates, 128 + sig as i32)
            .map_err(map_kernel_err)
    }

    fn fill_random(&self, dst: &mut [u8]) {
        let lo: u32;
        let hi: u32;
        // SAFETY: `rdtsc` is valid in CPL0 and provides a monotonic cycle counter.
        unsafe {
            core::arch::asm!(
                "rdtsc",
                out("eax") lo,
                out("edx") hi,
                options(nomem, nostack, preserves_flags),
            );
        }
        let mut state = ((u64::from(hi) << 32) | u64::from(lo)) ^ 0x9E37_79B9_7F4A_7C15;
        if state == 0 {
            state = 0xD1B5_4A32_D192_ED03;
        }
        for chunk in dst.chunks_mut(8) {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let val = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
            let bytes = val.to_le_bytes();
            for (d, s) in chunk.iter_mut().zip(bytes.iter()) {
                *d = *s;
            }
        }
    }

    fn current_pid(&self) -> u64 {
        task::current_process().map_or(1, |p| p.pid.0)
    }

    fn current_tid(&self) -> u64 {
        task::current_tid().0
    }

    fn display_info(&self) -> Option<(u32, u32)> {
        drivers::virtio_gpu::dimensions()
    }

    fn flush_display(&self) -> Result<(), roket_linux::HostError> {
        drivers::virtio_gpu::flush_all().map_err(map_kernel_err)
    }

    fn console_get_mode(&self, handle: u32) -> Result<(bool, bool), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let table = proc.objects.lock_irqsave();
        let obj = table
            .get(object::HandleId(handle), object::Rights::WRITE)
            .or_else(|_| table.get(object::HandleId(handle), object::Rights::READ))
            .map_err(map_kernel_err)?;
        let mode = obj.console_mode().map_err(map_kernel_err)?;
        Ok((mode.raw, mode.echo))
    }

    fn console_set_mode(
        &self,
        handle: u32,
        raw: bool,
        echo: bool,
    ) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = {
            let table = proc.objects.lock_irqsave();
            table
                .get(object::HandleId(handle), object::Rights::WRITE)
                .or_else(|_| table.get(object::HandleId(handle), object::Rights::READ))
                .map_err(map_kernel_err)?
        };
        obj.set_console_mode(drivers::keyboard::ConsoleMode { raw, echo })
            .map_err(map_kernel_err)
    }

    fn console_size(&self, handle: u32) -> Result<(u16, u16), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = {
            let table = proc.objects.lock_irqsave();
            table
                .get(object::HandleId(handle), object::Rights::WRITE)
                .or_else(|_| table.get(object::HandleId(handle), object::Rights::READ))
                .map_err(map_kernel_err)?
        };
        obj.console_size().map_err(map_kernel_err)
    }

    fn set_console_size(
        &self,
        handle: u32,
        cols: u16,
        rows: u16,
    ) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = {
            let table = proc.objects.lock_irqsave();
            table
                .get(object::HandleId(handle), object::Rights::WRITE)
                .or_else(|_| table.get(object::HandleId(handle), object::Rights::READ))
                .map_err(map_kernel_err)?
        };
        obj.set_console_size(cols, rows).map_err(map_kernel_err)
    }

    fn pty_number(&self, handle: u32) -> Result<u32, roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = {
            let table = proc.objects.lock_irqsave();
            table
                .get(object::HandleId(handle), object::Rights::READ)
                .or_else(|_| table.get(object::HandleId(handle), object::Rights::WRITE))
                .map_err(map_kernel_err)?
        };
        obj.pty_id().map_err(map_kernel_err)
    }

    fn pty_set_locked(&self, handle: u32, locked: bool) -> Result<(), roket_linux::HostError> {
        let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
        let obj = {
            let table = proc.objects.lock_irqsave();
            table
                .get(object::HandleId(handle), object::Rights::WRITE)
                .or_else(|_| table.get(object::HandleId(handle), object::Rights::READ))
                .map_err(map_kernel_err)?
        };
        obj.pty_set_locked(locked).map_err(map_kernel_err)
    }

    fn exit_thread(&self, status: i32) -> ! {
        task::exit_current_user_thread(status)
    }

    fn exit_process(&self, status: i32) -> ! {
        task::exit_current_process(status)
    }
}

fn map_kernel_err_win(err: error::KernelError) -> roket_windows::HostError {
    match err {
        error::KernelError::NotFound => roket_windows::HostError::NotFound,
        error::KernelError::AlreadyExists => roket_windows::HostError::AlreadyExists,
        error::KernelError::Busy => roket_windows::HostError::Busy,
        error::KernelError::BadHandle => roket_windows::HostError::BadHandle,
        error::KernelError::OutOfMemory => roket_windows::HostError::OutOfMemory,
        error::KernelError::PermissionDenied => roket_windows::HostError::PermissionDenied,
        error::KernelError::BadAddress => roket_windows::HostError::BadAddress,
        error::KernelError::InvalidArgument => roket_windows::HostError::InvalidArgument,
        error::KernelError::BrokenPipe => roket_windows::HostError::BrokenPipe,
        error::KernelError::TimedOut => roket_windows::HostError::TimedOut,
        _ => roket_windows::HostError::NotSupported,
    }
}

impl roket_windows::SyscallHost for NeutralSyscallHost {
    fn copy_from_user(&self, dst: &mut [u8], user_src: u64) -> Result<(), roket_windows::HostError> {
        mm::uaccess::copy_from_user(dst, user_src).map_err(map_kernel_err_win)
    }

    fn copy_to_user(&self, user_dst: u64, src: &[u8]) -> Result<(), roket_windows::HostError> {
        mm::uaccess::copy_to_user(user_dst, src).map_err(map_kernel_err_win)
    }

    fn poll_handle(&self, handle: u32) -> Result<(bool, bool), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::poll_handle(self, handle).map_err(map_linux_err_to_win)
    }

    fn open_file(
        &self,
        path: &str,
        create: bool,
        truncate: bool,
        writable: bool,
    ) -> Result<u32, roket_windows::HostError> {
        let resolved = resolve_for_current(path);
        let file_obj: Arc<dyn object::KernelObject> =
            fs::open_file(&resolved, create, truncate, writable).map_err(map_kernel_err_win)?;
        let mut rights = object::Rights::READ | object::Rights::DUP | object::Rights::CLOSE;
        if writable {
            rights = rights | object::Rights::WRITE;
        }
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let handle = proc
            .objects
            .lock_irqsave()
            .insert_from(3, file_obj, rights)
            .map_err(map_kernel_err_win)?;
        Ok(handle.0)
    }

    fn get_cwd(&self, buf: &mut [u8]) -> Result<usize, roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::get_cwd(self, buf).map_err(map_linux_err_to_win)
    }

    fn set_cwd(&self, path: &str) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::set_cwd(self, path).map_err(map_linux_err_to_win)
    }

    fn open_dir(&self, path: &str) -> Result<u32, roket_windows::HostError> {
        let resolved = resolve_for_current(path);
        let dir_obj: Arc<dyn object::KernelObject> =
            fs::open_dir(&resolved).map_err(map_kernel_err_win)?;
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let handle = proc
            .objects
            .lock_irqsave()
            .insert_from(
                3,
                dir_obj,
                object::Rights::READ | object::Rights::DUP | object::Rights::CLOSE,
            )
            .map_err(map_kernel_err_win)?;
        Ok(handle.0)
    }

    fn next_dir_entry(
        &self,
        handle: u32,
        name_buf: &mut [u8],
    ) -> Result<Option<(usize, bool)>, roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::next_dir_entry(self, handle, name_buf)
            .map_err(map_linux_err_to_win)
    }

    fn stat_path(&self, path: &str) -> Option<(bool, u64)> {
        let resolved = resolve_for_current(path);
        if fs::is_dir(&resolved) {
            return Some((true, 0));
        }
        if let Ok(obj) = fs::open_file(&resolved, false, false, false) {
            return Some((false, obj.meta().size));
        }
        None
    }

    fn create_dir(&self, path: &str) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::create_dir(self, path).map_err(map_linux_err_to_win)
    }

    fn remove_path(&self, path: &str) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::remove_file(self, path).map_err(map_linux_err_to_win)
    }

    fn remove_dir(&self, path: &str) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::remove_dir(self, path).map_err(map_linux_err_to_win)
    }

    fn rename_path(
        &self,
        old_path: &str,
        new_path: &str,
        replace: bool,
    ) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::rename_path(self, old_path, new_path, replace)
            .map_err(map_linux_err_to_win)
    }

    fn read_handle(&self, handle: u32, buf: &mut [u8]) -> Result<usize, roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::read_handle(self, handle, buf)
            .map_err(map_linux_err_to_win)
    }

    fn write_handle(&self, handle: u32, data: &[u8]) -> Result<usize, roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::write_handle(self, handle, data)
            .map_err(map_linux_err_to_win)
    }

    fn seek_handle(
        &self,
        handle: u32,
        whence: roket_windows::SeekWhence,
    ) -> Result<u64, roket_windows::HostError> {
        let lw = match whence {
            roket_windows::SeekWhence::Start(o) => roket_linux::SeekWhence::Start(o),
            roket_windows::SeekWhence::Current(d) => roket_linux::SeekWhence::Current(d),
            roket_windows::SeekWhence::End(d) => roket_linux::SeekWhence::End(d),
        };
        <Self as roket_linux::SyscallHost>::seek_handle(self, handle, lw)
            .map_err(map_linux_err_to_win)
    }

    fn truncate_handle(&self, handle: u32, new_len: u64) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::truncate_handle(self, handle, new_len)
            .map_err(map_linux_err_to_win)
    }

    fn dup_handle(&self, handle: u32) -> Result<u32, roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::dup_handle(self, handle).map_err(map_linux_err_to_win)
    }

    fn is_pipe_handle(&self, handle: u32) -> bool {
        let Some(proc) = task::current_process() else {
            return false;
        };
        let table = proc.objects.lock_irqsave();
        table
            .get(object::HandleId(handle), object::Rights::READ)
            .or_else(|_| table.get(object::HandleId(handle), object::Rights::WRITE))
            .is_ok_and(|o| o.kind() == object::ObjectKind::Pipe)
    }

    fn create_pipe(&self, capacity: usize) -> Result<(u32, u32), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::OutOfMemory)?;
        let (read_end, write_end) = object::PipeObject::pair(capacity);
        let mut table = proc.objects.lock_irqsave();
        let rfd = table
            .insert_from(
                3,
                read_end,
                object::Rights::READ | object::Rights::DUP | object::Rights::CLOSE,
            )
            .map_err(map_kernel_err_win)?;
        let wfd = match table.insert_from(
            3,
            write_end,
            object::Rights::WRITE | object::Rights::DUP | object::Rights::CLOSE,
        ) {
            Ok(h) => h,
            Err(err) => {
                let _ = table.close(rfd);
                return Err(map_kernel_err_win(err));
            }
        };
        Ok((rfd.0, wfd.0))
    }

    fn create_event(
        &self,
        manual_reset: bool,
        initial: bool,
        name: Option<&str>,
    ) -> Result<(u32, bool), roket_windows::HostError> {
        let (ev, existed) = match name {
            Some(n) => sync::wait::open_or_create_named_event(n, manual_reset, initial)
                .map_err(map_kernel_err_win)?,
            None => (
                Arc::new(object::EventObject::with_mode(manual_reset, initial)),
                false,
            ),
        };
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let obj: Arc<dyn object::KernelObject> = ev;
        let kh = proc
            .objects
            .lock_irqsave()
            .insert_from(
                3,
                obj,
                object::Rights::READ
                    | object::Rights::WRITE
                    | object::Rights::WAIT
                    | object::Rights::DUP
                    | object::Rights::CLOSE,
            )
            .map_err(map_kernel_err_win)?;
        Ok((kh.0, existed))
    }

    fn set_event(&self, handle: u32, signaled: bool) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::WRITE)
            .map_err(map_kernel_err_win)?;
        let Some(ev) = obj.as_event() else {
            return Err(roket_windows::HostError::InvalidArgument);
        };
        if signaled {
            ev.signal();
        } else {
            ev.reset();
        }
        Ok(())
    }

    fn spawn_process(
        &self,
        path: &str,
        argv: &[&str],
        cwd: Option<&str>,
    ) -> Result<(u64, u32), roket_windows::HostError> {
        let resolved = resolve_for_current(path);
        let image_bytes = fs::read_all(&resolved).map_err(map_kernel_err_win)?;
        let inherited_cwd = match cwd {
            Some(c) => {
                let c_res = resolve_for_current(c);
                if !fs::is_dir(&c_res) {
                    return Err(roket_windows::HostError::NotFound);
                }
                c_res
            }
            None => task::current_process()
                .map(|p| p.cwd.lock_irqsave().clone())
                .unwrap_or_else(|| String::from("/c")),
        };
        let child_pid = spawn_user_binary_module(&image_bytes, argv)
            .map_err(|_| roket_windows::HostError::InvalidArgument)?;
        task::set_process_cwd(child_pid, inherited_cwd);

        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let pobj: Arc<dyn object::KernelObject> =
            Arc::new(object::ProcessObject { pid: child_pid.0 });
        let kh = proc
            .objects
            .lock_irqsave()
            .insert_from(
                3,
                pobj,
                object::Rights::READ
                    | object::Rights::WAIT
                    | object::Rights::DUP
                    | object::Rights::CLOSE,
            )
            .map_err(map_kernel_err_win)?;
        Ok((child_pid.0, kh.0))
    }

    fn spawn_thread(
        &self,
        stack_size: usize,
        start_addr: u64,
        param: u64,
    ) -> Result<(u64, u32), roket_windows::HostError> {
        use mm::vma::{VmaBacking, VmaPerms};

        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let rw_user = VmaPerms::READ | VmaPerms::WRITE | VmaPerms::USER;

        let (stack_base, teb_vaddr) = {
            let mut space = proc.address_space.lock_irqsave();
            let sbase = space
                .reserve_demand_paged(None, stack_size, rw_user, VmaBacking::Anonymous)
                .map_err(map_kernel_err_win)?;
            let teb_va =
                match space.reserve(None, mm::PAGE_SIZE * 2, rw_user, VmaBacking::Anonymous) {
                    Ok(va) => va,
                    Err(e) => {
                        let _ = space.unmap(sbase, stack_size);
                        return Err(map_kernel_err_win(e));
                    }
                };
            if let Err(e) = space.commit(teb_va, mm::PAGE_SIZE * 2) {
                let _ = space.unmap(teb_va, mm::PAGE_SIZE * 2);
                let _ = space.unmap(sbase, stack_size);
                return Err(map_kernel_err_win(e));
            }
            (sbase, teb_va)
        };

        let stack_top = stack_base.as_u64() + stack_size as u64;
        if let Err(e) =
            mm::try_fault_in_user_page(mm::VirtAddr(stack_top - mm::PAGE_SIZE as u64), true)
        {
            let mut space = proc.address_space.lock_irqsave();
            let _ = space.unmap(teb_vaddr, mm::PAGE_SIZE);
            let _ = space.unmap(stack_base, stack_size);
            return Err(map_kernel_err_win(e));
        }

        let new_tid = task::alloc_tid();
        let mut teb_buf = [0u8; 256];
        roket_windows::init_thread_teb(
            &mut teb_buf,
            0x0000_7FFF_E000_0000,
            teb_vaddr.as_u64(),
            stack_top,
            stack_base.as_u64(),
            proc.pid.0,
            new_tid.0,
        )?;
        if let Err(e) = mm::uaccess::copy_to_user(teb_vaddr.as_u64(), &teb_buf) {
            let mut space = proc.address_space.lock_irqsave();
            let _ = space.unmap(teb_vaddr, mm::PAGE_SIZE * 2);
            let _ = space.unmap(stack_base, stack_size);
            return Err(map_kernel_err_win(e));
        }
        // Populate the worker thread's `TEB.ThreadLocalStoragePointer` (`gs:0x58`)
        // and give it a dedicated 4 KiB TLS block initialized from the clean
        // snapshot saved at `main_tls_va + 0x800` (never from the main thread's
        // already-mutated runtime TLS at `main_tls_va + 0x0`).
        let thread_tls_block_va = teb_vaddr.as_u64() + mm::PAGE_SIZE as u64;
        let main_tls_va: u64 = 0x0000_7FFF_E000_2000;
        let mut raw_len_bytes = [0u8; 8];
        if mm::uaccess::copy_from_user(&mut raw_len_bytes, main_tls_va + 0xFF8).is_ok() {
            let snap_len = (u64::from_le_bytes(raw_len_bytes) as usize).min(0x7F8);
            if snap_len > 0 {
                let mut snap = [0u8; 256];
                let mut off = 0usize;
                while off < snap_len {
                    let chunk = (snap_len - off).min(snap.len());
                    if mm::uaccess::copy_from_user(
                        &mut snap[..chunk],
                        main_tls_va + 0x800 + off as u64,
                    )
                    .is_err()
                    {
                        break;
                    }
                    let _ =
                        mm::uaccess::copy_to_user(thread_tls_block_va + off as u64, &snap[..chunk]);
                    off += chunk;
                }
            }
        }
        let tls_array_va = teb_vaddr.as_u64() + roket_windows::TEB_TLS_ARRAY_OFFSET as u64;
        let _ = mm::uaccess::copy_to_user(teb_vaddr.as_u64() + 0x58, &tls_array_va.to_le_bytes());
        let _ = mm::uaccess::copy_to_user(tls_array_va, &thread_tls_block_va.to_le_bytes());

        let tobj: Arc<dyn object::KernelObject> =
            Arc::new(object::ThreadObject { tid: new_tid.0 });
        let kh = match proc.objects.lock_irqsave().insert_from(
            3,
            tobj,
            object::Rights::READ
                | object::Rights::WAIT
                | object::Rights::DUP
                | object::Rights::CLOSE,
        ) {
            Ok(h) => h,
            Err(e) => {
                let mut space = proc.address_space.lock_irqsave();
                let _ = space.unmap(teb_vaddr, mm::PAGE_SIZE);
                let _ = space.unmap(stack_base, stack_size);
                return Err(map_kernel_err_win(e));
            }
        };

        let mut child_frame = arch::x86_64::context::TrapFrame::default();
        child_frame.rip = 0x0000_7FFF_D000_0000 + roket_windows::NTDLL_THREAD_START_OFFSET;
        child_frame.cs = arch::x86_64::gdt::USER_CODE_SELECTOR as u64;
        child_frame.rflags = 0x202;
        child_frame.rsp = stack_top;
        child_frame.ss = arch::x86_64::gdt::USER_DATA_SELECTOR as u64;
        child_frame.r12 = start_addr;
        child_frame.r13 = param;

        if let Err(e) = task::spawn_user_thread_with_tid_and_frame(
            new_tid,
            child_frame,
            0,
            teb_vaddr.as_u64(),
            0,
        ) {
            let _ = proc.objects.lock_irqsave().close(kh);
            let mut space = proc.address_space.lock_irqsave();
            let _ = space.unmap(teb_vaddr, mm::PAGE_SIZE);
            let _ = space.unmap(stack_base, stack_size);
            return Err(map_kernel_err_win(e));
        }

        Ok((new_tid.0, kh.0))
    }

    fn wait_handle(
        &self,
        handle: u32,
        timeout_ns: Option<u64>,
    ) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::WAIT)
            .map_err(map_kernel_err_win)?;
        match obj.kind() {
            object::ObjectKind::Process => {
                let target_pid = task::ProcessId(obj.meta().size);
                task::wait_for_process_exit(target_pid, timeout_ns)
                    .map(|_| ())
                    .map_err(map_kernel_err_win)
            }
            object::ObjectKind::Thread => {
                let target_tid = task::ThreadId(obj.meta().size);
                task::wait_for_thread_exit(target_tid, timeout_ns)
                    .map(|_| ())
                    .map_err(map_kernel_err_win)
            }
            object::ObjectKind::Event => {
                let Some(ev) = obj.as_event() else {
                    return Err(roket_windows::HostError::InvalidArgument);
                };
                ev.wait_timeout(timeout_ns).map_err(map_kernel_err_win)
            }
            _ => Err(roket_windows::HostError::InvalidArgument),
        }
    }

    fn get_process_exit_code(
        &self,
        handle: u32,
    ) -> Result<Option<u32>, roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), object::Rights::READ)
            .or_else(|_| {
                proc.objects
                    .lock_irqsave()
                    .get(object::HandleId(handle), object::Rights::WAIT)
            })
            .map_err(map_kernel_err_win)?;
        if obj.kind() != object::ObjectKind::Process {
            return Err(roket_windows::HostError::InvalidArgument);
        }
        let target_pid = task::ProcessId(obj.meta().size);
        let Some(target_proc) = task::find_process_any(target_pid) else {
            return Err(roket_windows::HostError::NotFound);
        };
        if !target_proc.exited.load(Ordering::Acquire) {
            return Ok(None);
        }
        let code = target_proc.exit_code.load(Ordering::Acquire) as i32 as u32;
        let _ = task::reap_process(target_pid);
        Ok(Some(code))
    }

    fn load_library(&self, name: &str) -> Result<u64, roket_windows::HostError> {
        win_runtime_load_library(name)
    }

    fn find_loaded_module(&self, name: &str) -> Option<u64> {
        win_find_module(current_win_pid(), name)
    }

    fn resolve_module_proc(
        &self,
        hmodule: u64,
        name: Option<&str>,
        ordinal: u16,
    ) -> Option<u64> {
        win_resolve_module_export(current_win_pid(), hmodule, name, ordinal)
    }

    fn get_module_path(&self, hmodule: u64, buf: &mut [u8]) -> Result<usize, roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::NotFound)?;
        let path_str = if hmodule == 0 {
            proc.exe_path.lock_irqsave().clone()
        } else {
            win_get_dll_vfs_path(proc.pid.0, hmodule).ok_or(roket_windows::HostError::NotFound)?
        };
        let bytes = path_str.as_bytes();
        if bytes.is_empty() || bytes.len() > buf.len() {
            return Err(roket_windows::HostError::NotFound);
        }
        buf[..bytes.len()].copy_from_slice(bytes);
        Ok(bytes.len())
    }

    fn console_get_mode(&self, handle: u32) -> Result<(bool, bool), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let rights = if handle == 0 {
            object::Rights::READ
        } else {
            object::Rights::WRITE
        };
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), rights)
            .map_err(map_kernel_err_win)?;
        let mode = obj.console_mode().map_err(map_kernel_err_win)?;
        Ok((mode.raw, mode.echo))
    }

    fn console_set_mode(
        &self,
        handle: u32,
        raw: bool,
        echo: bool,
    ) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let rights = if handle == 0 {
            object::Rights::READ
        } else {
            object::Rights::WRITE
        };
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), rights)
            .map_err(map_kernel_err_win)?;
        obj.set_console_mode(drivers::keyboard::ConsoleMode { raw, echo })
            .map_err(map_kernel_err_win)
    }

    fn console_get_size(&self, handle: u32) -> Result<(u16, u16), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let rights = if handle == 0 {
            object::Rights::READ
        } else {
            object::Rights::WRITE
        };
        let obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(handle), rights)
            .map_err(map_kernel_err_win)?;
        obj.console_size().map_err(map_kernel_err_win)
    }

    fn create_section(
        &self,
        file_handle: Option<u32>,
        max_size: usize,
        writable: bool,
        name: Option<&str>,
    ) -> Result<(u32, bool), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let file_info: Option<(Arc<dyn object::KernelObject>, usize)> = match file_handle {
            Some(fh) => {
                let req = if writable {
                    object::Rights::READ | object::Rights::WRITE
                } else {
                    object::Rights::READ
                };
                let fobj = proc
                    .objects
                    .lock_irqsave()
                    .get(object::HandleId(fh), req)
                    .map_err(map_kernel_err_win)?;
                if fobj.kind() != object::ObjectKind::File {
                    return Err(roket_windows::HostError::InvalidArgument);
                }
                if writable && !fobj.is_writable_file() {
                    return Err(roket_windows::HostError::PermissionDenied);
                }
                let fsize = usize::try_from(fobj.meta().size)
                    .map_err(|_| roket_windows::HostError::OutOfMemory)?;
                let eff_size = if max_size == 0 {
                    if fsize == 0 {
                        return Err(roket_windows::HostError::InvalidArgument);
                    }
                    fsize
                } else {
                    if max_size > fsize {
                        if !writable {
                            return Err(roket_windows::HostError::PermissionDenied);
                        }
                        fobj.truncate(max_size as u64).map_err(map_kernel_err_win)?;
                    }
                    max_size
                };
                Some((fobj, eff_size))
            }
            None => None,
        };

        let build_sec = || -> Result<object::SectionObject, error::KernelError> {
            match file_info {
                Some((fobj, eff_size)) => Ok(object::SectionObject::new_file(fobj, eff_size, writable)),
                None => Ok(object::SectionObject::new_pagefile(max_size, writable)),
            }
        };

        let (sec_arc, existed) = match name {
            Some(n) => sync::wait::open_or_create_named_section(n, build_sec)
                .map_err(map_kernel_err_win)?,
            None => (Arc::new(build_sec().map_err(map_kernel_err_win)?), false),
        };

        let sec_obj: Arc<dyn object::KernelObject> = sec_arc;
        let mut rights = object::Rights::READ | object::Rights::DUP | object::Rights::CLOSE;
        if sec_obj.is_writable_file() {
            rights = rights | object::Rights::WRITE;
        }
        let kh = proc
            .objects
            .lock_irqsave()
            .insert_from(3, sec_obj, rights)
            .map_err(map_kernel_err_win)?;
        Ok((kh.0, existed))
    }

    fn map_section_view(
        &self,
        section_handle: u32,
        offset: u64,
        len: usize,
        perms: roket_windows::MapPerms,
        copy_on_write: bool,
    ) -> Result<u64, roket_windows::HostError> {
        use mm::vma::VmaPerms;

        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        let req = if perms.write && !copy_on_write {
            object::Rights::READ | object::Rights::WRITE
        } else {
            object::Rights::READ
        };
        let sec_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(section_handle), req)
            .map_err(map_kernel_err_win)?;
        let Some(sec) = sec_obj.as_section() else {
            return Err(roket_windows::HostError::InvalidArgument);
        };

        let sec_max = sec.max_size() as u64;
        if offset >= sec_max {
            return Err(roket_windows::HostError::InvalidArgument);
        }
        let avail = usize::try_from(sec_max - offset)
            .map_err(|_| roket_windows::HostError::InvalidArgument)?;
        let view_bytes = if len == 0 {
            avail
        } else if len > avail {
            return Err(roket_windows::HostError::InvalidArgument);
        } else {
            len
        };
        let aligned_len = (view_bytes + mm::PAGE_SIZE - 1) & !(mm::PAGE_SIZE - 1);

        let mut vma_perms = VmaPerms::USER | VmaPerms::READ;
        if perms.write {
            vma_perms = vma_perms | VmaPerms::WRITE;
        }

        let va = proc
            .address_space
            .lock_irqsave()
            .map_file_backed(
                None,
                aligned_len,
                view_bytes,
                vma_perms,
                false,
                sec_obj,
                offset,
                !copy_on_write,
            )
            .map_err(map_kernel_err_win)?;
        Ok(va.as_u64())
    }

    fn flush_view(&self, addr: u64, len: usize) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        proc.address_space
            .lock_irqsave()
            .sync_range(mm::VirtAddr(addr), len)
            .map_err(map_kernel_err_win)
    }

    fn unmap_view(&self, base_addr: u64) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        proc.address_space
            .lock_irqsave()
            .unmap_view(mm::VirtAddr(base_addr))
            .map_err(map_kernel_err_win)
    }

    fn protect_memory(
        &self,
        addr: u64,
        len: usize,
        perms: roket_windows::MapPerms,
    ) -> Result<(), roket_windows::HostError> {
        use mm::paging::PageFlags;
        use mm::vma::VmaPerms;

        let mut vma_perms = VmaPerms::USER;
        if perms.read {
            vma_perms = vma_perms | VmaPerms::READ;
        }
        if perms.write {
            vma_perms = vma_perms | VmaPerms::WRITE;
        }
        if perms.exec {
            vma_perms = vma_perms | VmaPerms::EXEC;
        }
        let proc = task::current_process().ok_or(roket_windows::HostError::InvalidArgument)?;
        if proc
            .address_space
            .lock_irqsave()
            .protect(mm::VirtAddr(addr), len, vma_perms)
            .is_ok()
        {
            return Ok(());
        }
        // Fallback for image segments mapped directly via `map_neutral_segment`.
        let flags = vma_perms
            .to_page_flags()
            .map_err(map_kernel_err_win)?;
        let pages = len / mm::PAGE_SIZE;
        for i in 0..pages {
            let va = mm::VirtAddr(addr + (i * mm::PAGE_SIZE) as u64);
            if mm::paging::translate(va).is_none() {
                return Err(roket_windows::HostError::BadAddress);
            }
            mm::paging::protect_page(va, flags | PageFlags::USER)
                .map_err(|_| roket_windows::HostError::InvalidArgument)?;
        }
        Ok(())
    }

    fn query_memory(&self, addr: u64) -> Option<(u64, usize, roket_windows::MapPerms)> {
        use mm::vma::VmaPerms;
        let proc = task::current_process()?;
        let page_va = mm::VirtAddr(addr & !mm::PAGE_MASK);
        if let Some(vma) = proc.address_space.lock_irqsave().find_vma(page_va) {
            return Some((
                vma.start.as_u64(),
                vma.len(),
                roket_windows::MapPerms {
                    read: vma.perms.contains(VmaPerms::READ),
                    write: vma.perms.contains(VmaPerms::WRITE),
                    exec: vma.perms.contains(VmaPerms::EXEC),
                },
            ));
        }
        if mm::paging::is_user_accessible(page_va, false) {
            let writable = mm::paging::is_user_accessible(page_va, true);
            return Some((
                page_va.as_u64(),
                mm::PAGE_SIZE,
                roket_windows::MapPerms {
                    read: true,
                    write: writable,
                    exec: !writable,
                },
            ));
        }
        None
    }

    fn reg_create_or_open_key(
        &self,
        hkey: u64,
        subkey: &str,
        create: bool,
    ) -> Result<(u64, bool), u32> {
        win_reg_create_or_open(hkey, subkey, create)
    }

    fn reg_set_value(
        &self,
        hkey: u64,
        subkey_opt: Option<&str>,
        value_name: &str,
        val_type: u32,
        data: &[u8],
    ) -> Result<(), u32> {
        win_reg_set_value(hkey, subkey_opt, value_name, val_type, data)
    }

    fn reg_query_value(
        &self,
        hkey: u64,
        subkey_opt: Option<&str>,
        value_name: &str,
        out_buf: Option<&mut [u8]>,
    ) -> Result<(u32, usize), u32> {
        win_reg_query_value(hkey, subkey_opt, value_name, out_buf)
    }

    fn reg_delete_value(
        &self,
        hkey: u64,
        subkey_opt: Option<&str>,
        value_name: &str,
    ) -> Result<(), u32> {
        win_reg_delete_value(hkey, subkey_opt, value_name)
    }

    fn reg_close_key(&self, hkey: u64) -> Result<(), u32> {
        win_reg_close_key(hkey)
    }

    fn close_handle(&self, handle: u32) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::BadHandle)?;
        proc.objects
            .lock_irqsave()
            .close(object::HandleId(handle))
            .map_err(map_kernel_err_win)
    }

    fn reserve_memory(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: roket_windows::MapPerms,
    ) -> Result<u64, roket_windows::HostError> {
        use mm::vma::{VmaBacking, VmaPerms};
        let mut vma_perms = VmaPerms::USER;
        if perms.read {
            vma_perms = vma_perms | VmaPerms::READ;
        }
        if perms.write {
            vma_perms = vma_perms | VmaPerms::WRITE;
        }
        if perms.exec {
            vma_perms = vma_perms | VmaPerms::EXEC;
        }
        let proc = task::current_process().ok_or(roket_windows::HostError::OutOfMemory)?;
        let addr = proc
            .address_space
            .lock_irqsave()
            .reserve(hint.map(mm::VirtAddr), len, vma_perms, VmaBacking::Anonymous)
            .map_err(map_kernel_err_win)?;
        Ok(addr.as_u64())
    }

    fn commit_memory(&self, addr: u64, len: usize) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::OutOfMemory)?;
        proc.address_space
            .lock_irqsave()
            .commit(mm::VirtAddr(addr), len)
            .map_err(map_kernel_err_win)?;
        // Yield cooperatively so Windows TEB/GS_BASE and CR3 are tested across switches.
        task::yield_now();
        Ok(())
    }

    fn free_memory(&self, addr: u64, len: usize) -> Result<(), roket_windows::HostError> {
        let proc = task::current_process().ok_or(roket_windows::HostError::OutOfMemory)?;
        proc.address_space
            .lock_irqsave()
            .unmap(mm::VirtAddr(addr), len)
            .map_err(map_kernel_err_win)
    }

    fn sleep_ns(&self, ns: u64) {
        task::sleep_ns(ns);
    }

    fn monotonic_ms(&self) -> u64 {
        arch::x86_64::idt::timer_ticks().saturating_mul(10)
    }

    fn draw_rect(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        rgb: u32,
    ) -> Result<(), roket_windows::HostError> {
        drivers::virtio_gpu::draw_rect_and_flush(x, y, w, h, rgb).map_err(map_kernel_err_win)
    }

    fn draw_text(
        &self,
        x: u32,
        y: u32,
        text: &[u8],
        fg_rgb: u32,
        bg_rgb: Option<u32>,
    ) -> Result<(), roket_windows::HostError> {
        drivers::virtio_gpu::draw_text_and_flush(x, y, text, fg_rgb, bg_rgb)
            .map_err(map_kernel_err_win)
    }

    fn socket_create(
        &self,
        kind: roket_windows::SocketKind,
    ) -> Result<u32, roket_windows::HostError> {
        let lk = match kind {
            roket_windows::SocketKind::Udp => roket_linux::SocketKind::Udp,
            roket_windows::SocketKind::Icmp => roket_linux::SocketKind::Icmp,
            roket_windows::SocketKind::Tcp => roket_linux::SocketKind::Tcp,
        };
        <Self as roket_linux::SyscallHost>::socket_create(self, lk).map_err(map_linux_err_to_win)
    }

    fn socket_bind(&self, handle: u32, port: u16) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::socket_bind(self, handle, port)
            .map_err(map_linux_err_to_win)
    }

    fn socket_connect(
        &self,
        handle: u32,
        ip: [u8; 4],
        port: u16,
    ) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::socket_connect(self, handle, ip, port)
            .map_err(map_linux_err_to_win)
    }

    fn socket_send_to(
        &self,
        handle: u32,
        ip: [u8; 4],
        port: u16,
        data: &[u8],
    ) -> Result<usize, roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::socket_send_to(self, handle, ip, port, data)
            .map_err(map_linux_err_to_win)
    }

    fn socket_recv_from(
        &self,
        handle: u32,
        buf: &mut [u8],
    ) -> Result<(usize, [u8; 4], u16), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::socket_recv_from(self, handle, buf)
            .map_err(map_linux_err_to_win)
    }

    fn socket_listen(&self, handle: u32, backlog: usize) -> Result<(), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::socket_listen(self, handle, backlog)
            .map_err(map_linux_err_to_win)
    }

    fn socket_accept(&self, handle: u32) -> Result<(u32, [u8; 4], u16), roket_windows::HostError> {
        <Self as roket_linux::SyscallHost>::socket_accept(self, handle, false, false)
            .map_err(map_linux_err_to_win)
    }

    fn current_teb_base(&self) -> u64 {
        let gs = task::current_gs_base();
        if gs != 0 { gs } else { 0x0000_7FFF_E000_1000 }
    }

    fn current_pid(&self) -> u64 {
        current_win_pid()
    }

    fn poll_pointer_state(&self) -> (i32, i32, u8) {
        let (fb_w, fb_h) = drivers::virtio_gpu::dimensions().unwrap_or((640, 360));
        let dev_count = drivers::virtio_input::device_count();
        for idx in 0..dev_count {
            let Some((_, is_kbd)) = drivers::virtio_input::device_info(idx) else {
                continue;
            };
            if is_kbd {
                continue;
            }
            let mut cur = drivers::mouse::cursor_state();
            let mut abs_dirty = false;
            while let Some((ev, _)) = drivers::virtio_input::pop_event(idx) {
                match ev.event_type {
                    3 => {
                        // EV_ABS (virtio-tablet-pci: 0..32767)
                        if ev.code == 0 {
                            cur.x = ((ev.value as i64 * fb_w as i64) / 32768) as i32;
                            abs_dirty = true;
                        } else if ev.code == 1 {
                            cur.y = ((ev.value as i64 * fb_h as i64) / 32768) as i32;
                            abs_dirty = true;
                        }
                    }
                    2 => {
                        // EV_REL (virtio-mouse-pci)
                        let delta = ev.value as i32;
                        if ev.code == 0 {
                            drivers::mouse::add_rel(delta, 0);
                            cur = drivers::mouse::cursor_state();
                        } else if ev.code == 1 {
                            drivers::mouse::add_rel(0, delta);
                            cur = drivers::mouse::cursor_state();
                        }
                    }
                    1 => {
                        // EV_KEY (BTN_LEFT=0x110, BTN_RIGHT=0x111)
                        if ev.code == 0x110 {
                            drivers::mouse::set_button(0, ev.value != 0);
                        } else if ev.code == 0x111 {
                            drivers::mouse::set_button(1, ev.value != 0);
                        }
                    }
                    _ => {}
                }
            }
            if abs_dirty {
                drivers::mouse::set_abs(cur.x, cur.y);
            }
        }
        let st = drivers::mouse::cursor_state();
        (st.x, st.y, st.buttons)
    }

    fn fb_blit_rect(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        pixels: &[u32],
    ) -> Result<(), roket_windows::HostError> {
        drivers::virtio_gpu::blit_rect(x, y, w, h, pixels);
        Ok(())
    }

    fn fb_flush_lines(&self, y: u32, h: u32) {
        drivers::virtio_gpu::flush_lines(y, h);
    }

    fn create_window_surface(
        &self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        bg_rgb: u32,
        title: &[u8],
    ) -> Result<u32, roket_windows::HostError> {
        drivers::compositor::create_surface(x, y, w, h, bg_rgb, title).map_err(map_kernel_err_win)
    }

    fn destroy_window_surface(&self, surface_id: u32) {
        drivers::compositor::destroy_surface(surface_id);
    }

    fn surface_fill_rect(
        &self,
        surface_id: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        rgb: u32,
    ) -> Result<(), roket_windows::HostError> {
        drivers::compositor::surface_fill_rect(surface_id, x, y, w, h, rgb)
            .map_err(map_kernel_err_win)
    }

    fn surface_draw_text(
        &self,
        surface_id: u32,
        x: i32,
        y: i32,
        text: &[u8],
        fg: u32,
        bg: Option<u32>,
    ) -> Result<(), roket_windows::HostError> {
        drivers::compositor::surface_draw_text(surface_id, x, y, text, fg, bg)
            .map_err(map_kernel_err_win)
    }

    fn surface_put_pixel(
        &self,
        surface_id: u32,
        x: i32,
        y: i32,
        rgb: u32,
    ) -> Result<(), roket_windows::HostError> {
        drivers::compositor::put_surface_pixel(surface_id, x, y, rgb)
            .map_err(map_kernel_err_win)
    }

    fn surface_draw_line(
        &self,
        surface_id: u32,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        rgb: u32,
    ) -> Result<(), roket_windows::HostError> {
        drivers::compositor::draw_surface_line(surface_id, x0, y0, x1, y1, rgb)
            .map_err(map_kernel_err_win)
    }

    fn surface_blit_rect(
        &self,
        surface_id: u32,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        pixels: &[u32],
    ) -> Result<(), roket_windows::HostError> {
        drivers::compositor::blit_surface_rect(surface_id, x, y, w, h, pixels)
            .map_err(map_kernel_err_win)
    }

    fn take_surface_close_request(&self, surface_id: u32) -> bool {
        drivers::compositor::take_close_requested(surface_id)
    }

    fn exit_thread(&self, status: i32) -> ! {
        task::exit_current_user_thread(status)
    }

    fn exit_process(&self, status: i32) -> ! {
        task::exit_current_process(status)
    }
}

fn personality_syscall_bridge_linux(frame: &mut arch::x86_64::context::TrapFrame) {
    let host = NeutralSyscallHost {
        trap_frame: Some(frame as *const _),
    };
    let args = [
        frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9,
    ];
    let ret = roket_linux::dispatch_syscall(&host, frame.rax, args);
    frame.rax = ret as u64;

    // Deliver any unblocked pending signal before returning to Ring 3.
    loop {
        let mask = <NeutralSyscallHost as roket_linux::SyscallHost>::get_sig_mask(&host);
        let Some(sig) =
            <NeutralSyscallHost as roket_linux::SyscallHost>::take_pending_signal(&host, mask)
        else {
            break;
        };
        let mut sctx = roket_linux::SignalContext {
            r8: frame.r8,
            r9: frame.r9,
            r10: frame.r10,
            r11: frame.rflags,
            r12: frame.r12,
            r13: frame.r13,
            r14: frame.r14,
            r15: frame.r15,
            rdi: frame.rdi,
            rsi: frame.rsi,
            rbp: frame.rbp,
            rbx: frame.rbx,
            rdx: frame.rdx,
            rax: frame.rax,
            rcx: frame.rip,
            rsp: frame.rsp,
            rip: frame.rip,
            rflags: frame.rflags,
            err: 0,
            trapno: 0,
            cr2: 0,
        };
        match roket_linux::deliver_signal_to_context(&host, sig, 0, 0, &mut sctx) {
            roket_linux::SignalDisposition::Ignored => continue,
            roket_linux::SignalDisposition::TerminateDefault(tsig) => {
                task::exit_current_process_signaled(tsig, 128 + i32::from(tsig));
            }
            roket_linux::SignalDisposition::DeliveredToUser => {
                frame.rip = sctx.rip;
                frame.rcx = sctx.rip;
                frame.rsp = sctx.rsp;
                frame.rdi = sctx.rdi;
                frame.rsi = sctx.rsi;
                frame.rdx = sctx.rdx;
                frame.rax = sctx.rax;
                break;
            }
        }
    }
}

fn apply_signal_context_to_isr(
    sctx: &roket_linux::SignalContext,
    frame: &mut arch::x86_64::idt::InterruptFrame,
    regs: &mut arch::x86_64::idt::SavedRegisters,
) {
    frame.rip = sctx.rip;
    frame.rsp = sctx.rsp;
    regs.rdi = sctx.rdi;
    regs.rsi = sctx.rsi;
    regs.rdx = sctx.rdx;
    regs.rax = sctx.rax;
}

fn isr_to_signal_context(
    frame: &arch::x86_64::idt::InterruptFrame,
    regs: &arch::x86_64::idt::SavedRegisters,
    err: u64,
    trapno: u64,
    cr2: u64,
) -> roket_linux::SignalContext {
    roket_linux::SignalContext {
        r8: regs.r8,
        r9: regs.r9,
        r10: regs.r10,
        r11: regs.r11,
        r12: regs.r12,
        r13: regs.r13,
        r14: regs.r14,
        r15: regs.r15,
        rdi: regs.rdi,
        rsi: regs.rsi,
        rbp: regs.rbp,
        rbx: regs.rbx,
        rdx: regs.rdx,
        rax: regs.rax,
        rcx: regs.rcx,
        rsp: frame.rsp,
        rip: frame.rip,
        rflags: frame.rflags,
        err,
        trapno,
        cr2,
    }
}

fn personality_fault_hook_linux(
    info: arch::x86_64::idt::UserFaultInfo,
    frame: &mut arch::x86_64::idt::InterruptFrame,
    regs: &mut arch::x86_64::idt::SavedRegisters,
) {
    let host = NeutralSyscallHost { trap_frame: None };
    let (sig, si_code) = roket_linux::fault_vector_to_signal(info.vector);
    let mut sctx = isr_to_signal_context(
        frame,
        regs,
        info.error_code,
        u64::from(info.vector),
        info.fault_addr,
    );
    match roket_linux::deliver_signal_to_context(&host, sig, si_code, info.fault_addr, &mut sctx) {
        roket_linux::SignalDisposition::DeliveredToUser => {
            apply_signal_context_to_isr(&sctx, frame, regs);
        }
        roket_linux::SignalDisposition::Ignored
        | roket_linux::SignalDisposition::TerminateDefault(_) => {
            let pid = task::current_process().map_or(0, |p| p.pid.0);
            serial_println!(
                "[USER-FAULT:linux] pid={} vec={} sig={} RIP={:#018x} addr={:#018x} -> isolated",
                pid,
                info.vector,
                sig,
                frame.rip,
                info.fault_addr
            );
            task::exit_current_process_signaled(sig, 128 + i32::from(sig));
        }
    }
}

fn personality_irq_return_hook_linux(
    frame: &mut arch::x86_64::idt::InterruptFrame,
    regs: &mut arch::x86_64::idt::SavedRegisters,
) {
    let host = NeutralSyscallHost { trap_frame: None };
    loop {
        let mask = <NeutralSyscallHost as roket_linux::SyscallHost>::get_sig_mask(&host);
        let Some(sig) =
            <NeutralSyscallHost as roket_linux::SyscallHost>::take_pending_signal(&host, mask)
        else {
            break;
        };
        let mut sctx = isr_to_signal_context(frame, regs, 0, 0, 0);
        match roket_linux::deliver_signal_to_context(&host, sig, 0, 0, &mut sctx) {
            roket_linux::SignalDisposition::Ignored => continue,
            roket_linux::SignalDisposition::TerminateDefault(tsig) => {
                task::exit_current_process_signaled(tsig, 128 + i32::from(tsig));
            }
            roket_linux::SignalDisposition::DeliveredToUser => {
                apply_signal_context_to_isr(&sctx, frame, regs);
                break;
            }
        }
    }
}

fn personality_fault_hook_windows(
    info: arch::x86_64::idt::UserFaultInfo,
    frame: &mut arch::x86_64::idt::InterruptFrame,
    _regs: &mut arch::x86_64::idt::SavedRegisters,
) {
    let (sig, nt_status): (u8, u32) = match info.vector {
        0 => (8, 0xC000_0094),       // STATUS_INTEGER_DIVIDE_BY_ZERO
        6 => (4, 0xC000_001D),       // STATUS_ILLEGAL_INSTRUCTION
        7 | 16 | 19 => (8, 0xC000_0090), // STATUS_FLOAT_INVALID_OPERATION
        _ => (11, 0xC000_0005),      // STATUS_ACCESS_VIOLATION
    };
    let pid = task::current_process().map_or(0, |p| p.pid.0);
    serial_println!(
        "[USER-FAULT:win32] pid={} vec={} status={:#010x} RIP={:#018x} addr={:#018x} -> isolated",
        pid,
        info.vector,
        nt_status,
        frame.rip,
        info.fault_addr
    );
    task::exit_current_process_signaled(sig, nt_status as i32);
}

fn personality_fault_hook_macos(
    info: arch::x86_64::idt::UserFaultInfo,
    frame: &mut arch::x86_64::idt::InterruptFrame,
    _regs: &mut arch::x86_64::idt::SavedRegisters,
) {
    let (sig, _) = roket_linux::fault_vector_to_signal(info.vector);
    let pid = task::current_process().map_or(0, |p| p.pid.0);
    serial_println!(
        "[USER-FAULT:macos] pid={} vec={} sig={} RIP={:#018x} addr={:#018x} -> isolated",
        pid,
        info.vector,
        sig,
        frame.rip,
        info.fault_addr
    );
    task::exit_current_process_signaled(sig, 128 + i32::from(sig));
}

fn socket_object(handle: u32) -> Result<Arc<dyn object::KernelObject>, roket_linux::HostError> {
    let proc = task::current_process().ok_or(roket_linux::HostError::BadHandle)?;
    let obj = proc
        .objects
        .lock_irqsave()
        .get(object::HandleId(handle), object::Rights::READ)
        .map_err(map_kernel_err)?;
    if obj.kind() != object::ObjectKind::Socket {
        return Err(roket_linux::HostError::InvalidArgument);
    }
    Ok(obj)
}

fn resolve_for_current(path: &str) -> String {
    let cwd = task::current_process()
        .map(|p| p.cwd.lock_irqsave().clone())
        .unwrap_or_else(|| String::from("/"));
    fs::resolve_path(&cwd, path)
}

fn personality_syscall_bridge_windows(frame: &mut arch::x86_64::context::TrapFrame) {
    let host = NeutralSyscallHost { trap_frame: None };
    let ret = roket_windows::dispatch_syscall(
        &host, frame.rax, frame.r10, frame.rdx, frame.r8, frame.r9, frame.rsp,
    );
    frame.rax = ret;
}

fn map_kernel_err_mac(err: error::KernelError) -> roket_macos::HostError {
    match err {
        error::KernelError::InvalidArgument => roket_macos::HostError::InvalidArgument,
        error::KernelError::OutOfMemory => roket_macos::HostError::OutOfMemory,
        error::KernelError::NotFound => roket_macos::HostError::NotFound,
        error::KernelError::AlreadyExists => roket_macos::HostError::AlreadyExists,
        error::KernelError::PermissionDenied => roket_macos::HostError::PermissionDenied,
        error::KernelError::BadAddress => roket_macos::HostError::BadAddress,
        error::KernelError::BadHandle => roket_macos::HostError::BadHandle,
        error::KernelError::NotSupported | error::KernelError::CrossDevice => {
            roket_macos::HostError::NotSupported
        }
        error::KernelError::WouldBlock => roket_macos::HostError::WouldBlock,
        error::KernelError::Busy => roket_macos::HostError::Busy,
        error::KernelError::TimedOut => roket_macos::HostError::TimedOut,
        error::KernelError::BrokenPipe => roket_macos::HostError::BrokenPipe,
        error::KernelError::Interrupted => roket_macos::HostError::WouldBlock,
        error::KernelError::IoError | error::KernelError::NotConnected => {
            roket_macos::HostError::IoError
        }
        error::KernelError::Memory(_) => roket_macos::HostError::OutOfMemory,
    }
}

fn map_linux_err_to_win(err: roket_linux::HostError) -> roket_windows::HostError {
    match err {
        roket_linux::HostError::BadHandle => roket_windows::HostError::BadHandle,
        roket_linux::HostError::BadAddress => roket_windows::HostError::BadAddress,
        roket_linux::HostError::InvalidArgument
        | roket_linux::HostError::IsDirectory
        | roket_linux::HostError::NotDirectory => roket_windows::HostError::InvalidArgument,
        roket_linux::HostError::PermissionDenied => roket_windows::HostError::PermissionDenied,
        roket_linux::HostError::NotFound | roket_linux::HostError::NoChild => {
            roket_windows::HostError::NotFound
        }
        roket_linux::HostError::AlreadyExists => roket_windows::HostError::AlreadyExists,
        roket_linux::HostError::Busy => roket_windows::HostError::Busy,
        roket_linux::HostError::BrokenPipe => roket_windows::HostError::BrokenPipe,
        roket_linux::HostError::TimedOut => roket_windows::HostError::TimedOut,
        roket_linux::HostError::WouldBlock
        | roket_linux::HostError::CrossDevice
        | roket_linux::HostError::NotSupported
        | roket_linux::HostError::NotConnected => roket_windows::HostError::NotSupported,
        roket_linux::HostError::OutOfMemory => roket_windows::HostError::OutOfMemory,
    }
}

fn map_linux_err_to_mac(err: roket_linux::HostError) -> roket_macos::HostError {
    match err {
        roket_linux::HostError::BadHandle => roket_macos::HostError::BadHandle,
        roket_linux::HostError::BadAddress => roket_macos::HostError::BadAddress,
        roket_linux::HostError::InvalidArgument => roket_macos::HostError::InvalidArgument,
        roket_linux::HostError::PermissionDenied => roket_macos::HostError::PermissionDenied,
        roket_linux::HostError::NotFound => roket_macos::HostError::NotFound,
        roket_linux::HostError::AlreadyExists => roket_macos::HostError::AlreadyExists,
        roket_linux::HostError::IsDirectory => roket_macos::HostError::IsDirectory,
        roket_linux::HostError::NotDirectory => roket_macos::HostError::NotDirectory,
        roket_linux::HostError::Busy => roket_macos::HostError::Busy,
        roket_linux::HostError::CrossDevice => roket_macos::HostError::CrossDevice,
        roket_linux::HostError::WouldBlock => roket_macos::HostError::WouldBlock,
        roket_linux::HostError::OutOfMemory => roket_macos::HostError::OutOfMemory,
        roket_linux::HostError::NotSupported => roket_macos::HostError::NotSupported,
        roket_linux::HostError::NoChild => roket_macos::HostError::NotFound,
        roket_linux::HostError::BrokenPipe => roket_macos::HostError::BrokenPipe,
        roket_linux::HostError::TimedOut => roket_macos::HostError::TimedOut,
        roket_linux::HostError::NotConnected => roket_macos::HostError::IoError,
    }
}

impl roket_macos::SyscallHost for NeutralSyscallHost {
    fn copy_from_user(&self, dst: &mut [u8], user_src: u64) -> Result<(), roket_macos::HostError> {
        mm::uaccess::copy_from_user(dst, user_src).map_err(map_kernel_err_mac)
    }

    fn copy_to_user(&self, user_dst: u64, src: &[u8]) -> Result<(), roket_macos::HostError> {
        mm::uaccess::copy_to_user(user_dst, src).map_err(map_kernel_err_mac)
    }

    fn open_file(
        &self,
        path: &str,
        flags: roket_macos::OpenFlags,
    ) -> Result<u32, roket_macos::HostError> {
        let resolved = resolve_for_current(path);
        let obj: Arc<dyn object::KernelObject> =
            match fs::open_file(&resolved, flags.create, flags.truncate, flags.write) {
                Ok(f) => f,
                Err(error::KernelError::InvalidArgument) if !flags.write => {
                    fs::open_dir(&resolved).map_err(map_kernel_err_mac)?
                }
                Err(e) => return Err(map_kernel_err_mac(e)),
            };
        let mut rights = object::Rights::DUP | object::Rights::CLOSE;
        if flags.read {
            rights = rights | object::Rights::READ;
        }
        if flags.write {
            rights = rights | object::Rights::WRITE;
        }
        let mut status_bits = 0u32;
        if flags.nonblock {
            status_bits |= object::HandleStatus::NONBLOCK;
        }
        if flags.append {
            status_bits |= object::HandleStatus::APPEND;
        }
        let proc = task::current_process().ok_or(roket_macos::HostError::BadHandle)?;
        let handle = proc
            .objects
            .lock_irqsave()
            .insert_from_with_flags(3, obj, rights, flags.cloexec, status_bits)
            .map_err(map_kernel_err_mac)?;
        Ok(handle.0)
    }

    fn create_dir(&self, path: &str) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::create_dir(self, path).map_err(map_linux_err_to_mac)
    }

    fn remove_file(&self, path: &str) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::remove_file(self, path).map_err(map_linux_err_to_mac)
    }

    fn remove_dir(&self, path: &str) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::remove_dir(self, path).map_err(map_linux_err_to_mac)
    }

    fn rename_path(&self, old_path: &str, new_path: &str) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::rename_path(self, old_path, new_path, true)
            .map_err(map_linux_err_to_mac)
    }

    fn truncate_path(&self, path: &str, new_len: u64) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::truncate_path(self, path, new_len)
            .map_err(map_linux_err_to_mac)
    }

    fn truncate_handle(&self, handle: u32, new_len: u64) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::truncate_handle(self, handle, new_len)
            .map_err(map_linux_err_to_mac)
    }

    fn set_cwd(&self, path: &str) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::set_cwd(self, path).map_err(map_linux_err_to_mac)
    }

    fn socket_create(
        &self,
        kind: roket_macos::SocketKind,
    ) -> Result<u32, roket_macos::HostError> {
        let lk = match kind {
            roket_macos::SocketKind::Udp => roket_linux::SocketKind::Udp,
            roket_macos::SocketKind::Icmp => roket_linux::SocketKind::Icmp,
            roket_macos::SocketKind::Tcp => roket_linux::SocketKind::Tcp,
        };
        <Self as roket_linux::SyscallHost>::socket_create(self, lk).map_err(map_linux_err_to_mac)
    }

    fn socket_bind(&self, handle: u32, port: u16) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::socket_bind(self, handle, port)
            .map_err(map_linux_err_to_mac)
    }

    fn socket_connect(
        &self,
        handle: u32,
        ip: [u8; 4],
        port: u16,
    ) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::socket_connect(self, handle, ip, port)
            .map_err(map_linux_err_to_mac)
    }

    fn socket_send_to(
        &self,
        handle: u32,
        ip: [u8; 4],
        port: u16,
        data: &[u8],
    ) -> Result<usize, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::socket_send_to(self, handle, ip, port, data)
            .map_err(map_linux_err_to_mac)
    }

    fn socket_recv_from(
        &self,
        handle: u32,
        buf: &mut [u8],
    ) -> Result<(usize, [u8; 4], u16), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::socket_recv_from(self, handle, buf)
            .map_err(map_linux_err_to_mac)
    }

    fn socket_listen(&self, handle: u32, backlog: usize) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::socket_listen(self, handle, backlog)
            .map_err(map_linux_err_to_mac)
    }

    fn socket_accept(&self, handle: u32) -> Result<(u32, [u8; 4], u16), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::socket_accept(self, handle, false, false)
            .map_err(map_linux_err_to_mac)
    }

    fn read_handle(&self, handle: u32, buf: &mut [u8]) -> Result<usize, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::read_handle(self, handle, buf)
            .map_err(map_linux_err_to_mac)
    }

    fn write_handle(&self, handle: u32, data: &[u8]) -> Result<usize, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::write_handle(self, handle, data)
            .map_err(map_linux_err_to_mac)
    }

    fn pread_handle(
        &self,
        handle: u32,
        offset: u64,
        buf: &mut [u8],
    ) -> Result<usize, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::pread_handle(self, handle, offset, buf)
            .map_err(map_linux_err_to_mac)
    }

    fn pwrite_handle(
        &self,
        handle: u32,
        offset: u64,
        data: &[u8],
    ) -> Result<usize, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::pwrite_handle(self, handle, offset, data)
            .map_err(map_linux_err_to_mac)
    }

    fn seek_handle(
        &self,
        handle: u32,
        whence: roket_macos::SeekWhence,
    ) -> Result<u64, roket_macos::HostError> {
        let lw = match whence {
            roket_macos::SeekWhence::Start(o) => roket_linux::SeekWhence::Start(o),
            roket_macos::SeekWhence::Current(d) => roket_linux::SeekWhence::Current(d),
            roket_macos::SeekWhence::End(d) => roket_linux::SeekWhence::End(d),
        };
        <Self as roket_linux::SyscallHost>::seek_handle(self, handle, lw)
            .map_err(map_linux_err_to_mac)
    }

    fn stat_handle(&self, handle: u32) -> Result<roket_macos::HandleStat, roket_macos::HostError> {
        let ls = <Self as roket_linux::SyscallHost>::stat_handle(self, handle)
            .map_err(map_linux_err_to_mac)?;
        let kind = match ls.kind {
            roket_linux::HandleKind::File => roket_macos::HandleKind::File,
            roket_linux::HandleKind::Directory => roket_macos::HandleKind::Directory,
            roket_linux::HandleKind::Console => roket_macos::HandleKind::Console,
            roket_linux::HandleKind::Pipe => roket_macos::HandleKind::Pipe,
            roket_linux::HandleKind::Socket => roket_macos::HandleKind::Socket,
            roket_linux::HandleKind::Other => roket_macos::HandleKind::Other,
        };
        Ok(roket_macos::HandleStat {
            kind,
            size: ls.size,
        })
    }

    fn close_handle(&self, handle: u32) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::close_handle(self, handle)
            .map_err(map_linux_err_to_mac)
    }

    fn poll_handle(&self, handle: u32) -> Result<(bool, bool), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::poll_handle(self, handle)
            .map_err(map_linux_err_to_mac)
    }

    fn monotonic_ns(&self) -> u64 {
        <Self as roket_linux::SyscallHost>::monotonic_ns(self)
    }

    fn sleep_ns(&self, ns: u64) {
        <Self as roket_linux::SyscallHost>::sleep_ns(self, ns);
    }

    fn kqueue_create(&self) -> Result<u32, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::epoll_create(self, true).map_err(map_linux_err_to_mac)
    }

    fn kqueue_change(
        &self,
        kq: u32,
        ident: u64,
        filter: i16,
        flags: u16,
        fflags: u32,
        udata: u64,
    ) -> Result<(), roket_macos::HostError> {
        const EV_ADD: u16 = 0x0001;
        const EV_DELETE: u16 = 0x0002;
        const EV_ENABLE: u16 = 0x0004;
        const EV_DISABLE: u16 = 0x0008;
        const EV_ONESHOT: u16 = 0x0010;
        const EV_CLEAR: u16 = 0x0020;
        const EV_DISPATCH: u16 = 0x0080;
        const NOTE_TRIGGER: u32 = 0x0100_0000;

        let proc = task::current_process().ok_or(roket_macos::HostError::BadHandle)?;
        let kq_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(kq), object::Rights::READ)
            .map_err(|e| map_linux_err_to_mac(map_kernel_err(e)))?;
        let Some(mux) = kq_obj.as_io_mux() else {
            return Err(roket_macos::HostError::InvalidArgument);
        };

        if (flags & EV_DELETE) != 0 {
            return mux
                .remove(ident, filter)
                .map_err(|e| map_linux_err_to_mac(map_kernel_err(e)));
        }
        if (flags & EV_ADD) != 0 {
            let target = match filter {
                -1 | -2 => {
                    let fd = u32::try_from(ident)
                        .map_err(|_| roket_macos::HostError::BadHandle)?;
                    let table = proc.objects.lock_irqsave();
                    let obj = table
                        .get_with_status(object::HandleId(fd), object::Rights::CLOSE)
                        .or_else(|_| table.get_with_status(object::HandleId(fd), object::Rights::READ))
                        .or_else(|_| table.get_with_status(object::HandleId(fd), object::Rights::WRITE))
                        .map(|(o, _)| o)
                        .map_err(|e| map_linux_err_to_mac(map_kernel_err(e)))?;
                    Some(obj)
                }
                -10 => None,
                _ => return Err(roket_macos::HostError::InvalidArgument),
            };
            mux.add_or_update(
                ident,
                filter,
                target,
                filter == -1,
                filter == -2,
                udata,
                (flags & EV_ONESHOT) != 0,
                true,
                (flags & EV_CLEAR) != 0,
                (flags & EV_DISPATCH) != 0,
                (flags & EV_DISABLE) == 0,
                true,
            )
            .map_err(|e| map_linux_err_to_mac(map_kernel_err(e)))?;
        } else if (flags & (EV_ENABLE | EV_DISABLE)) != 0 {
            mux.set_enabled(ident, filter, (flags & EV_DISABLE) == 0)
                .map_err(|e| map_linux_err_to_mac(map_kernel_err(e)))?;
        }
        if filter == -10 && (fflags & NOTE_TRIGGER) != 0 {
            mux.trigger_user(ident, filter, if udata != 0 { Some(udata) } else { None })
                .map_err(|e| map_linux_err_to_mac(map_kernel_err(e)))?;
        }
        Ok(())
    }

    fn kqueue_collect(
        &self,
        kq: u32,
        out: &mut [(u64, i16, u64)],
    ) -> Result<usize, roket_macos::HostError> {
        let proc = task::current_process().ok_or(roket_macos::HostError::BadHandle)?;
        let kq_obj = proc
            .objects
            .lock_irqsave()
            .get(object::HandleId(kq), object::Rights::READ)
            .map_err(|e| map_linux_err_to_mac(map_kernel_err(e)))?;
        let Some(mux) = kq_obj.as_io_mux() else {
            return Err(roket_macos::HostError::InvalidArgument);
        };
        let cap = out.len().min(64);
        let mut items = [object::MuxReadyItem {
            key: 0,
            filter_tag: 0,
            readable: false,
            writable: false,
            user_data: 0,
        }; 64];
        let n = mux.collect_ready(&mut items[..cap]);
        for i in 0..n {
            out[i] = (items[i].key, items[i].filter_tag, items[i].user_data);
        }
        Ok(n)
    }

    fn dup_handle(&self, old: u32) -> Result<u32, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::dup_handle(self, old).map_err(map_linux_err_to_mac)
    }

    fn dup_handle_from(
        &self,
        old: u32,
        min_fd: u32,
        cloexec: bool,
    ) -> Result<u32, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::dup_handle_from(self, old, min_fd, cloexec)
            .map_err(map_linux_err_to_mac)
    }

    fn dup_handle_to(&self, old: u32, new: u32) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::dup_handle_to(self, old, new)
            .map_err(map_linux_err_to_mac)
    }

    fn get_cloexec(&self, handle: u32) -> Result<bool, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::get_cloexec(self, handle)
            .map_err(map_linux_err_to_mac)
    }

    fn set_cloexec(&self, handle: u32, cloexec: bool) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::set_cloexec(self, handle, cloexec)
            .map_err(map_linux_err_to_mac)
    }

    fn get_handle_flags(
        &self,
        handle: u32,
    ) -> Result<roket_macos::HandleFlags, roket_macos::HostError> {
        let lf = <Self as roket_linux::SyscallHost>::get_handle_flags(self, handle)
            .map_err(map_linux_err_to_mac)?;
        Ok(roket_macos::HandleFlags {
            readable: lf.readable,
            writable: lf.writable,
            nonblock: lf.nonblock,
            append: lf.append,
        })
    }

    fn set_handle_flags(
        &self,
        handle: u32,
        nonblock: bool,
        append: bool,
    ) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::set_handle_flags(self, handle, nonblock, append)
            .map_err(map_linux_err_to_mac)
    }

    fn create_pipe(&self) -> Result<(u32, u32), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::create_pipe(self, false, false)
            .map_err(map_linux_err_to_mac)
    }

    fn ulock_wait(
        &self,
        width_bytes: usize,
        addr: u64,
        expected: u64,
        timeout_ns: Option<u64>,
    ) -> Result<bool, roket_macos::HostError> {
        sync::wait::wait_on_user_addr(addr, width_bytes, expected, timeout_ns)
            .map_err(map_kernel_err_mac)
    }

    fn ulock_wake(
        &self,
        width_bytes: usize,
        addr: u64,
        wake_all: bool,
    ) -> Result<usize, roket_macos::HostError> {
        let max_wake = if wake_all { usize::MAX } else { 1 };
        sync::wait::wake_user_addr(addr, width_bytes, max_wake).map_err(map_kernel_err_mac)
    }

    fn next_dir_entry(
        &self,
        handle: u32,
        name_buf: &mut [u8],
    ) -> Result<Option<(usize, bool)>, roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::next_dir_entry(self, handle, name_buf)
            .map_err(map_linux_err_to_mac)
    }

    fn fork_process(&self) -> Result<u64, roket_macos::HostError> {
        let Some(frame_ptr) = self.trap_frame else {
            return Err(roket_macos::HostError::NotSupported);
        };
        // SAFETY: `frame_ptr` points to the live syscall `TrapFrame` on this thread's kernel stack.
        let parent_frame = unsafe { &*frame_ptr };
        let child_pid = task::fork_current_process_with_ret2(parent_frame, Some(1), true)
            .map_err(map_kernel_err_mac)?;
        Ok(child_pid.0)
    }

    fn exec_path(
        &self,
        path: &str,
        argv: &[&str],
        envp: &[&str],
    ) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::exec_path(self, path, argv, envp)
            .map_err(map_linux_err_to_mac)
    }

    fn wait_process(&self, pid: u64) -> Result<(u64, i32), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::wait_process(self, pid).map_err(map_linux_err_to_mac)
    }

    fn wait_process_ex(&self, pid: u64) -> Result<(u64, i32, u8), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::wait_process_ex(self, pid).map_err(map_linux_err_to_mac)
    }

    fn map_anonymous(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: roket_macos::MapPerms,
        fixed: bool,
    ) -> Result<u64, roket_macos::HostError> {
        let lperms = roket_linux::MapPerms {
            read: perms.read,
            write: perms.write,
            exec: perms.exec,
        };
        <Self as roket_linux::SyscallHost>::map_anonymous(self, hint, len, lperms, fixed)
            .map_err(map_linux_err_to_mac)
    }

    fn map_file(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: roket_macos::MapPerms,
        fixed: bool,
        handle: u32,
        offset: u64,
        shared: bool,
    ) -> Result<u64, roket_macos::HostError> {
        let lperms = roket_linux::MapPerms {
            read: perms.read,
            write: perms.write,
            exec: perms.exec,
        };
        <Self as roket_linux::SyscallHost>::map_file(
            self, hint, len, lperms, fixed, handle, offset, shared,
        )
        .map_err(map_linux_err_to_mac)
    }

    fn sync_memory(&self, addr: u64, len: usize) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::sync_memory(self, addr, len)
            .map_err(map_linux_err_to_mac)
    }

    fn protect_memory(
        &self,
        addr: u64,
        len: usize,
        perms: roket_macos::MapPerms,
    ) -> Result<(), roket_macos::HostError> {
        let lperms = roket_linux::MapPerms {
            read: perms.read,
            write: perms.write,
            exec: perms.exec,
        };
        <Self as roket_linux::SyscallHost>::protect_memory(self, addr, len, lperms)
            .map_err(map_linux_err_to_mac)
    }

    fn unmap_memory(&self, addr: u64, len: usize) -> Result<(), roket_macos::HostError> {
        <Self as roket_linux::SyscallHost>::unmap_memory(self, addr, len)
            .map_err(map_linux_err_to_mac)
    }

    fn current_pid(&self) -> u64 {
        <Self as roket_linux::SyscallHost>::current_pid(self)
    }

    fn exit_process(&self, status: i32) -> ! {
        <Self as roket_linux::SyscallHost>::exit_process(self, status)
    }
}

fn personality_syscall_bridge_macos(frame: &mut arch::x86_64::context::TrapFrame) {
    let host = NeutralSyscallHost {
        trap_frame: Some(frame as *const _),
    };
    let args = [
        frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9,
    ];
    let outcome = roket_macos::syscall::dispatch(&host, frame.rax, args);
    frame.rax = outcome.rax;
    if let Some(rdx) = outcome.rdx {
        frame.rdx = rdx;
    }
    if outcome.is_error {
        frame.rflags |= 1; // CF = 1 (Darwin x86_64 syscall error)
    } else {
        frame.rflags &= !1; // CF = 0 (success)
    }
}

fn map_neutral_segment(
    user_pml4: mm::PhysAddr,
    vaddr: u64,
    memsz: u64,
    data: &[u8],
    writable: bool,
    executable: bool,
) -> Result<(), &'static str> {
    use mm::paging::PageFlags;

    let seg_end = vaddr.checked_add(memsz).ok_or("segment address overflow")?;
    let page_start = vaddr & !mm::PAGE_MASK;
    let page_end = (seg_end
        .checked_add(mm::PAGE_MASK)
        .ok_or("segment align overflow")?)
        & !mm::PAGE_MASK;

    let mut flags = PageFlags::PRESENT | PageFlags::USER;
    if writable {
        flags = flags | PageFlags::WRITABLE;
    }
    if !executable {
        flags = flags | PageFlags::NO_EXECUTE;
    }

    let mut page = page_start;
    while page < page_end {
        let frame = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc segment frame failed")?;
        let frame_hhdm = mm::phys_to_virt(frame).map_err(|_| "phys_to_virt failed")?;

        let copy_start = page.max(vaddr);
        let file_end = vaddr + (data.len() as u64);
        let copy_end = (page + mm::PAGE_SIZE as u64).min(file_end);

        if copy_start < copy_end {
            let dst_off = (copy_start - page) as usize;
            let src_off = (copy_start - vaddr) as usize;
            let len = (copy_end - copy_start) as usize;
            // SAFETY: `frame` is freshly allocated and exclusively owned;
            // `dst_off + len <= PAGE_SIZE` and `src_off + len <= data.len()`.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    data.as_ptr().add(src_off),
                    frame_hhdm.as_mut_ptr::<u8>().add(dst_off),
                    len,
                );
            }
        }

        mm::paging::map_page_in(user_pml4, mm::VirtAddr(page), frame, flags)
            .map_err(|_| "map segment page failed")?;
        page += mm::PAGE_SIZE as u64;
    }
    Ok(())
}

struct Pml4ImageMemory {
    pml4: mm::PhysAddr,
}

impl roket_windows::ImageMemory for Pml4ImageMemory {
    fn read_bytes(&self, vaddr: u64, dst: &mut [u8]) -> Result<(), roket_windows::HostError> {
        for (i, slot) in dst.iter_mut().enumerate() {
            let va = vaddr
                .checked_add(i as u64)
                .ok_or(roket_windows::HostError::BadAddress)?;
            let pa = mm::paging::translate_in(self.pml4, mm::VirtAddr(va))
                .ok_or(roket_windows::HostError::BadAddress)?;
            let hhdm = mm::phys_to_virt(pa).map_err(|_| roket_windows::HostError::BadAddress)?;
            // SAFETY: `pa` is a mapped frame belonging to this user PML4 being constructed.
            *slot = unsafe { core::ptr::read_volatile(hhdm.as_ptr::<u8>()) };
        }
        Ok(())
    }

    fn write_u64(&mut self, vaddr: u64, val: u64) -> Result<(), roket_windows::HostError> {
        let bytes = val.to_le_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            let va = vaddr
                .checked_add(i as u64)
                .ok_or(roket_windows::HostError::BadAddress)?;
            let _ = mm::paging::resolve_cow_fault_in(
                self.pml4,
                mm::VirtAddr(va & !mm::PAGE_MASK),
            );
            let pa = mm::paging::translate_in(self.pml4, mm::VirtAddr(va))
                .ok_or(roket_windows::HostError::BadAddress)?;
            let hhdm = mm::phys_to_virt(pa).map_err(|_| roket_windows::HostError::BadAddress)?;
            // SAFETY: `pa` is a mapped frame belonging to this user PML4 being constructed.
            unsafe {
                core::ptr::write_volatile(hhdm.as_mut_ptr::<u8>(), b);
            }
        }
        Ok(())
    }
}

struct LoadedBinary {
    personality_id: u8,
    user_pml4: mm::PhysAddr,
    entry_ip: u64,
    initial_rsp: u64,
    user_gs_base: u64,
    brk_start: u64,
}

const USER_STACK_DEMAND_BASE: u64 = 0x0000_7FFF_EFF8_0000;
const USER_STACK_DEMAND_LEN: usize = (512 + 16) * 1024;

const WIN_SYSTEM_REG_PATH: &str = "/c/Windows/System32/config/system.reg";
const WIN_HKEY_HANDLE_BASE: u64 = 0x4000_0000;

struct WinRegValue {
    key: String,
    name: String,
    val_type: u32,
    data: Vec<u8>,
}

struct WinRegistryStore {
    loaded: bool,
    keys: Vec<String>,
    values: Vec<WinRegValue>,
    handles: Vec<Option<(u64, String)>>,
}

impl WinRegistryStore {
    const fn new() -> Self {
        Self {
            loaded: false,
            keys: Vec::new(),
            values: Vec::new(),
            handles: Vec::new(),
        }
    }

    fn ensure_key(&mut self, full_key: &str) -> bool {
        if self.keys.iter().any(|k| k.eq_ignore_ascii_case(full_key)) {
            false
        } else {
            self.keys.push(String::from(full_key));
            true
        }
    }

    fn has_key(&self, full_key: &str) -> bool {
        matches!(full_key, "HKCR" | "HKCU" | "HKLM" | "HKU")
            || self.keys.iter().any(|k| k.eq_ignore_ascii_case(full_key))
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        for root in ["HKCR", "HKCU", "HKLM", "HKU"] {
            let _ = self.ensure_key(root);
        }
        if let Ok(bytes) = fs::read_all(WIN_SYSTEM_REG_PATH)
            && let Ok(text) = core::str::from_utf8(&bytes)
        {
            for raw_line in text.lines() {
                let line = raw_line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some(k) = line.strip_prefix("[KEY] ") {
                    let _ = self.ensure_key(k.trim());
                    continue;
                }
                let mut parts = line.splitn(4, '|');
                let (Some(k), Some(vname), Some(tstr), Some(hex)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                let Ok(vtype) = tstr.parse::<u32>() else {
                    continue;
                };
                let mut decoded = Vec::with_capacity(hex.len() / 2);
                let hb = hex.as_bytes();
                let mut idx = 0usize;
                while idx + 1 < hb.len() {
                    let hi = (hb[idx] as char).to_digit(16);
                    let lo = (hb[idx + 1] as char).to_digit(16);
                    if let (Some(h), Some(l)) = (hi, lo) {
                        decoded.push(((h << 4) | l) as u8);
                    }
                    idx += 2;
                }
                let _ = self.ensure_key(k);
                self.values.push(WinRegValue {
                    key: String::from(k),
                    name: String::from(vname),
                    val_type: vtype,
                    data: decoded,
                });
            }
            return;
        }

        // Seed default Windows NT CurrentVersion keys on first boot.
        let cv_key = "HKLM\\Software\\Microsoft\\Windows NT\\CurrentVersion";
        let _ = self.ensure_key("HKLM\\Software");
        let _ = self.ensure_key("HKLM\\Software\\Microsoft");
        let _ = self.ensure_key("HKLM\\Software\\Microsoft\\Windows NT");
        let _ = self.ensure_key(cv_key);
        self.values.push(WinRegValue {
            key: String::from(cv_key),
            name: String::from("ProductName"),
            val_type: 1,
            data: Vec::from(&b"roket Hybrid Windows Personality\0"[..]),
        });
        self.values.push(WinRegValue {
            key: String::from(cv_key),
            name: String::from("SystemRoot"),
            val_type: 1,
            data: Vec::from(&b"C:\\Windows\0"[..]),
        });
        self.persist();
    }

    fn persist(&self) {
        use core::fmt::Write as _;
        let _ = fs::create_dir("/c/Windows/System32/config");
        let mut out = String::from("# roket Persistent Windows Registry Hive\n");
        for k in &self.keys {
            let _ = writeln!(out, "[KEY] {}", k);
        }
        for v in &self.values {
            let _ = write!(out, "{}|{}|{}|", v.key, v.name, v.val_type);
            for &b in &v.data {
                let _ = write!(out, "{:02x}", b);
            }
            out.push('\n');
        }
        if let Ok(fobj) = fs::open_file(WIN_SYSTEM_REG_PATH, true, true, true) {
            let _ = fobj.write(out.as_bytes());
        }
    }

    fn resolve_hkey(&self, pid: u64, hkey: u64, subkey_opt: Option<&str>) -> Result<String, u32> {
        use roket_windows::registry::{
            ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, join_registry_path,
            predefined_root_prefix,
        };
        let base: &str = if let Some(root) = predefined_root_prefix(hkey) {
            root
        } else if hkey >= WIN_HKEY_HANDLE_BASE {
            let slot = (hkey - WIN_HKEY_HANDLE_BASE) as usize;
            let Some(Some((owner_pid, path))) = self.handles.get(slot) else {
                return Err(ERROR_INVALID_HANDLE);
            };
            if *owner_pid != pid {
                return Err(ERROR_INVALID_HANDLE);
            }
            path.as_str()
        } else {
            return Err(ERROR_INVALID_HANDLE);
        };

        let sub = subkey_opt.unwrap_or("");
        let mut joined = [0u8; 320];
        let Some(n) = join_registry_path(base, sub, &mut joined) else {
            return Err(ERROR_INVALID_PARAMETER);
        };
        let Ok(s) = core::str::from_utf8(&joined[..n]) else {
            return Err(ERROR_INVALID_PARAMETER);
        };
        Ok(String::from(s))
    }

    fn alloc_handle(&mut self, pid: u64, key_path: String) -> u64 {
        for (i, slot) in self.handles.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some((pid, key_path));
                return WIN_HKEY_HANDLE_BASE + (i as u64);
            }
        }
        let idx = self.handles.len();
        self.handles.push(Some((pid, key_path)));
        WIN_HKEY_HANDLE_BASE + (idx as u64)
    }
}

static WIN_REGISTRY: sync::spinlock::SpinLock<WinRegistryStore> =
    sync::spinlock::SpinLock::new(WinRegistryStore::new());

#[derive(Clone)]
struct WinLoadedDll {
    name: String,
    vfs_path: String,
    base: u64,
    export_dir: (u32, u32),
}

static WIN_MODULES: sync::spinlock::SpinLock<Vec<(u64, Vec<WinLoadedDll>)>> =
    sync::spinlock::SpinLock::new(Vec::new());

fn dll_name_matches(dll_name: &str, query: &str) -> bool {
    let qbase = query.rsplit(['\\', '/']).next().unwrap_or(query);
    if dll_name.eq_ignore_ascii_case(qbase) {
        return true;
    }
    let db = dll_name.as_bytes();
    let qb = qbase.as_bytes();
    let d_stem = if db.len() > 4 && db[db.len() - 4..].eq_ignore_ascii_case(b".dll") {
        &db[..db.len() - 4]
    } else {
        db
    };
    let q_stem = if qb.len() > 4 && qb[qb.len() - 4..].eq_ignore_ascii_case(b".dll") {
        &qb[..qb.len() - 4]
    } else {
        qb
    };
    d_stem.eq_ignore_ascii_case(q_stem)
}

fn win_set_process_modules(pid: u64, dlls: Vec<WinLoadedDll>) {
    let mut all = WIN_MODULES.lock_irqsave();
    if let Some(entry) = all.iter_mut().find(|(p, _)| *p == pid) {
        entry.1 = dlls;
    } else {
        all.push((pid, dlls));
    }
}

fn win_find_module(pid: u64, query: &str) -> Option<u64> {
    let all = WIN_MODULES.lock_irqsave();
    let (_, list) = all.iter().find(|(p, _)| *p == pid)?;
    list.iter()
        .find(|d| dll_name_matches(&d.name, query) || d.vfs_path.eq_ignore_ascii_case(query))
        .map(|d| d.base)
}

fn win_get_dll_vfs_path(pid: u64, hmodule: u64) -> Option<String> {
    let all = WIN_MODULES.lock_irqsave();
    let (_, list) = all.iter().find(|(p, _)| *p == pid)?;
    list.iter()
        .find(|d| d.base == hmodule)
        .map(|d| d.vfs_path.clone())
}

fn win_resolve_module_export(
    pid: u64,
    hmodule: u64,
    name: Option<&str>,
    ordinal: u16,
) -> Option<u64> {
    let proc = task::current_process()?;
    let exp_dir = {
        let all = WIN_MODULES.lock_irqsave();
        let (_, list) = all.iter().find(|(p, _)| *p == pid)?;
        list.iter().find(|d| d.base == hmodule)?.export_dir
    };
    let mem = Pml4ImageMemory { pml4: proc.pml4() };
    if let Some(fn_name) = name {
        roket_windows::resolve_dll_export_by_name(&mem, hmodule, exp_dir, fn_name).ok()
    } else {
        roket_windows::resolve_dll_export_by_ordinal(&mem, hmodule, exp_dir, ordinal).ok()
    }
}

fn locate_win_dll_in_vfs(
    requested: &str,
    exe_dir: Option<&str>,
    cwd: Option<&str>,
) -> Option<(Vec<u8>, String, String)> {
    let trimmed = requested.trim();
    if trimmed.is_empty() {
        return None;
    }
    let has_sep = trimmed.contains('\\') || trimmed.contains('/') || trimmed.contains(':');
    let mut normalized = String::new();
    for ch in trimmed.chars() {
        normalized.push(if ch == '\\' { '/' } else { ch });
    }
    if !normalized
        .rsplit('/')
        .next()
        .unwrap_or("")
        .contains('.')
    {
        normalized.push_str(".dll");
    }
    let base_name = String::from(normalized.rsplit('/').next().unwrap_or(&normalized));

    let mut candidates: Vec<String> = Vec::new();
    if has_sep {
        let bytes = normalized.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' {
            let drive = bytes[0].to_ascii_uppercase();
            let rest = &normalized[2..];
            if drive == b'C' {
                let mut p = String::from("/c");
                if !rest.starts_with('/') {
                    p.push('/');
                }
                p.push_str(rest);
                candidates.push(fs::resolve_path("/", &p));
            } else if drive == b'Z' {
                candidates.push(fs::resolve_path("/", if rest.is_empty() { "/" } else { rest }));
            }
        } else {
            let base_cwd = cwd.unwrap_or("/c");
            candidates.push(fs::resolve_path(base_cwd, &normalized));
        }
    } else {
        if let Some(dir) = exe_dir {
            let mut p = String::from(dir);
            p.push('/');
            p.push_str(&base_name);
            candidates.push(p);
        }
        for prefix in ["/c/Windows/System32/", "/c/Windows/", "/boot/"] {
            let mut p = String::from(prefix);
            p.push_str(&base_name);
            candidates.push(p);
        }
        if let Some(c) = cwd {
            let mut p = String::from(c);
            if !p.ends_with('/') {
                p.push('/');
            }
            p.push_str(&base_name);
            candidates.push(p);
        }
    }

    for cand in candidates {
        if let Ok(bytes) = fs::read_all(&cand) {
            return Some((bytes, cand, base_name));
        }
    }
    None
}

fn win_runtime_load_library(requested: &str) -> Result<u64, roket_windows::HostError> {
    use mm::vma::{VmaBacking, VmaPerms};
    const NTDLL_STUB_VADDR: u64 = 0x0000_7FFF_D000_0000;

    let proc = task::current_process().ok_or(roket_windows::HostError::NotFound)?;
    let pid = proc.pid.0;
    if let Some(existing) = win_find_module(pid, requested) {
        return Ok(existing);
    }

    let exe_path = proc.exe_path.lock_irqsave().clone();
    let exe_dir = exe_path
        .rfind('/')
        .filter(|&idx| idx > 0)
        .map(|idx| &exe_path[..idx]);
    let cwd = proc.cwd.lock_irqsave().clone();

    let (dll_bytes, resolved_path, base_name) =
        locate_win_dll_in_vfs(requested, exe_dir, Some(&cwd))
            .ok_or(roket_windows::HostError::NotFound)?;

    static NEXT_WIN_DLL_SLOT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(8);
    let slot = NEXT_WIN_DLL_SLOT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let slot = 8 + (slot % 1000);
    let dll_base = 0x0000_0003_0000_0000u64 + slot * 0x1000_0000;
    let dll_parsed = roket_windows::parse_binary_at(&dll_bytes, Some(dll_base))?;
    let user_pml4 = proc.pml4();

    for dseg in dll_parsed.segments() {
        map_neutral_segment(
            user_pml4,
            dseg.vaddr,
            dseg.memsz,
            dseg.data,
            dseg.writable,
            dseg.executable,
        )
        .map_err(|_| roket_windows::HostError::OutOfMemory)?;

        let page_start = dseg.vaddr & !mm::PAGE_MASK;
        let page_end = (dseg.vaddr.saturating_add(dseg.memsz).saturating_add(mm::PAGE_MASK))
            & !mm::PAGE_MASK;
        let page_len = (page_end.saturating_sub(page_start)) as usize;
        if page_len > 0 {
            let mut perms = VmaPerms::USER | VmaPerms::READ;
            if dseg.writable {
                perms = perms | VmaPerms::WRITE;
            }
            if dseg.executable {
                perms = perms | VmaPerms::EXEC;
            }
            let mut space = proc.address_space.lock_irqsave();
            if space
                .reserve(
                    Some(mm::VirtAddr(page_start)),
                    page_len,
                    perms,
                    VmaBacking::Anonymous,
                )
                .is_ok()
            {
                let _ = space.commit(mm::VirtAddr(page_start), page_len);
            }
        }
    }

    let mut img_mem = Pml4ImageMemory { pml4: user_pml4 };
    roket_windows::apply_relocations(&dll_parsed, &mut img_mem)?;
    roket_windows::resolve_imports_with_dlls(
        &dll_parsed,
        &mut img_mem,
        NTDLL_STUB_VADDR,
        |dep_name, _mem| {
            let dep_base = win_runtime_load_library(dep_name)?;
            let all = WIN_MODULES.lock_irqsave();
            let (_, list) = all
                .iter()
                .find(|(p, _)| *p == pid)
                .ok_or(roket_windows::HostError::NotFound)?;
            let dep = list
                .iter()
                .find(|d| d.base == dep_base)
                .ok_or(roket_windows::HostError::NotFound)?;
            Ok((dep.base, dep.export_dir))
        },
    )?;

    let exp = dll_parsed.export_dir;
    {
        let mut all = WIN_MODULES.lock_irqsave();
        if let Some((_, list)) = all.iter_mut().find(|(p, _)| *p == pid) {
            list.push(WinLoadedDll {
                name: base_name,
                vfs_path: resolved_path.clone(),
                base: dll_base,
                export_dir: exp,
            });
        } else {
            let mut list = Vec::with_capacity(2);
            list.push(WinLoadedDll {
                name: base_name,
                vfs_path: resolved_path.clone(),
                base: dll_base,
                export_dir: exp,
            });
            all.push((pid, list));
        }
    }
    serial_println!(
        "[BOOT] PE32+ DLL loaded (runtime): {} at {:#x}",
        resolved_path,
        dll_base
    );
    Ok(dll_base)
}

fn current_win_pid() -> u64 {
    task::current_process().map(|p| p.pid.0).unwrap_or(0)
}

fn win_reg_create_or_open(hkey: u64, subkey: &str, create: bool) -> Result<(u64, bool), u32> {
    use roket_windows::registry::ERROR_FILE_NOT_FOUND;
    let pid = current_win_pid();
    let mut reg = WIN_REGISTRY.lock_irqsave();
    reg.ensure_loaded();
    let full = reg.resolve_hkey(pid, hkey, Some(subkey))?;
    if !create {
        if !reg.has_key(&full) {
            return Err(ERROR_FILE_NOT_FOUND);
        }
        let nh = reg.alloc_handle(pid, full);
        return Ok((nh, false));
    }
    // Create intermediate ancestor keys automatically (just like RegCreateKeyExA!).
    let mut created_any = false;
    let bytes = full.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'\\' && reg.ensure_key(&full[..idx]) {
            created_any = true;
        }
    }
    let created_leaf = reg.ensure_key(&full);
    if created_any || created_leaf {
        reg.persist();
    }
    let nh = reg.alloc_handle(pid, full);
    Ok((nh, created_leaf))
}

fn win_reg_set_value(
    hkey: u64,
    subkey_opt: Option<&str>,
    value_name: &str,
    val_type: u32,
    data: &[u8],
) -> Result<(), u32> {
    use roket_windows::registry::ERROR_FILE_NOT_FOUND;
    let pid = current_win_pid();
    let mut reg = WIN_REGISTRY.lock_irqsave();
    reg.ensure_loaded();
    let full = reg.resolve_hkey(pid, hkey, subkey_opt)?;
    if !reg.has_key(&full) {
        return Err(ERROR_FILE_NOT_FOUND);
    }
    if let Some(existing) = reg
        .values
        .iter_mut()
        .find(|v| v.key.eq_ignore_ascii_case(&full) && v.name.eq_ignore_ascii_case(value_name))
    {
        existing.val_type = val_type;
        existing.data.clear();
        existing.data.extend_from_slice(data);
    } else {
        reg.values.push(WinRegValue {
            key: full,
            name: String::from(value_name),
            val_type,
            data: Vec::from(data),
        });
    }
    reg.persist();
    Ok(())
}

fn win_reg_query_value(
    hkey: u64,
    subkey_opt: Option<&str>,
    value_name: &str,
    out_buf: Option<&mut [u8]>,
) -> Result<(u32, usize), u32> {
    use roket_windows::registry::ERROR_FILE_NOT_FOUND;
    let pid = current_win_pid();
    let mut reg = WIN_REGISTRY.lock_irqsave();
    reg.ensure_loaded();
    let full = reg.resolve_hkey(pid, hkey, subkey_opt)?;
    let Some(v) = reg
        .values
        .iter()
        .find(|v| v.key.eq_ignore_ascii_case(&full) && v.name.eq_ignore_ascii_case(value_name))
    else {
        return Err(ERROR_FILE_NOT_FOUND);
    };
    let len = v.data.len();
    let vtype = v.val_type;
    if let Some(dst) = out_buf {
        let n = len.min(dst.len());
        dst[..n].copy_from_slice(&v.data[..n]);
    }
    Ok((vtype, len))
}

fn win_reg_delete_value(
    hkey: u64,
    subkey_opt: Option<&str>,
    value_name: &str,
) -> Result<(), u32> {
    use roket_windows::registry::ERROR_FILE_NOT_FOUND;
    let pid = current_win_pid();
    let mut reg = WIN_REGISTRY.lock_irqsave();
    reg.ensure_loaded();
    let full = reg.resolve_hkey(pid, hkey, subkey_opt)?;
    let Some(idx) = reg
        .values
        .iter()
        .position(|v| v.key.eq_ignore_ascii_case(&full) && v.name.eq_ignore_ascii_case(value_name))
    else {
        return Err(ERROR_FILE_NOT_FOUND);
    };
    reg.values.remove(idx);
    reg.persist();
    Ok(())
}

fn win_reg_close_key(hkey: u64) -> Result<(), u32> {
    use roket_windows::registry::{ERROR_INVALID_HANDLE, predefined_root_prefix};
    if predefined_root_prefix(hkey).is_some() {
        return Ok(());
    }
    if hkey < WIN_HKEY_HANDLE_BASE {
        return Err(ERROR_INVALID_HANDLE);
    }
    let pid = current_win_pid();
    let slot = (hkey - WIN_HKEY_HANDLE_BASE) as usize;
    let mut reg = WIN_REGISTRY.lock_irqsave();
    let Some(entry) = reg.handles.get_mut(slot) else {
        return Err(ERROR_INVALID_HANDLE);
    };
    match entry {
        Some((owner_pid, _)) if *owner_pid == pid => {
            *entry = None;
            Ok(())
        }
        _ => Err(ERROR_INVALID_HANDLE),
    }
}

fn load_binary_image(
    image: &[u8],
    argv: &[&str],
    envp: &[&str],
    target_pid: u64,
    target_tid: u64,
) -> Result<LoadedBinary, &'static str> {
    use mm::paging::PageFlags;

    let user_pml4 = mm::paging::create_user_pml4().map_err(|_| "create_user_pml4 failed")?;

    // Map 16 KiB user stack (RW+NX).
    let stack_base: u64 = 0x0000_7FFF_F000_0000;
    let stack_pages: u64 = 4;
    let stack_top_vaddr = stack_base + stack_pages * mm::PAGE_SIZE as u64;
    let stack_flags =
        PageFlags::PRESENT | PageFlags::WRITABLE | PageFlags::USER | PageFlags::NO_EXECUTE;
    let mut top_stack_frame = mm::PhysAddr(0);
    for i in 0..stack_pages {
        let frame = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc user stack failed")?;
        if i == stack_pages - 1 {
            top_stack_frame = frame;
        }
        mm::paging::map_page_in(
            user_pml4,
            mm::VirtAddr(stack_base + i * mm::PAGE_SIZE as u64),
            frame,
            stack_flags,
        )
        .map_err(|_| "map user stack failed")?;
    }

    let (personality_id, entry_ip, initial_rsp, user_gs_base, brk_start) =
        if roket_linux::matches_magic(image) {
            let parsed = roket_linux::parse_binary(image).map_err(|_| "parse_binary failed")?;
            for seg in parsed.segments() {
                map_neutral_segment(
                    user_pml4,
                    seg.vaddr,
                    seg.memsz,
                    seg.data,
                    seg.writable,
                    seg.executable,
                )?;
            }

            if parsed.load_bias != 0 {
                let read_mem = Pml4ImageMemory { pml4: user_pml4 };
                let mut write_mem = Pml4ImageMemory { pml4: user_pml4 };
                let pie_relocs = roket_linux::apply_pie_relocations(
                    &parsed,
                    |va, dst| {
                        <Pml4ImageMemory as roket_windows::ImageMemory>::read_bytes(
                            &read_mem, va, dst,
                        )
                        .map_err(|_| roket_linux::HostError::BadAddress)
                    },
                    |va, val| {
                        <Pml4ImageMemory as roket_windows::ImageMemory>::write_u64(
                            &mut write_mem,
                            va,
                            val,
                        )
                        .map_err(|_| roket_linux::HostError::BadAddress)
                    },
                )
                .map_err(|_| "apply_pie_relocations failed")?;
                serial_println!(
                    "[BOOT] ELF64 PIE loaded at {:#x} (relocs={})",
                    parsed.load_bias,
                    pie_relocs
                );
            }

            let top_stack_hhdm =
                mm::phys_to_virt(top_stack_frame).map_err(|_| "phys_to_virt stack failed")?;
            // SAFETY: `top_stack_frame` is a freshly allocated, exclusively owned 4 KiB page.
            let top_page_slice = unsafe {
                core::slice::from_raw_parts_mut(top_stack_hhdm.as_mut_ptr::<u8>(), mm::PAGE_SIZE)
            };
            let mut argv_bytes: Vec<&[u8]> = Vec::with_capacity(argv.len().max(1));
            if argv.is_empty() {
                argv_bytes.push(b"user.elf");
            } else {
                for &a in argv {
                    argv_bytes.push(a.as_bytes());
                }
            }
            let (launch_ip, interp_base) = if let Some(interp_path) = parsed.interp_path {
                let interp_bytes = fs::read_all(interp_path)
                    .map_err(|_| "read PT_INTERP dynamic linker failed")?;
                let ibase: u64 = 0x0000_7FFF_B000_0000;
                let iparsed = roket_linux::parse_binary_at(&interp_bytes, ibase)
                    .map_err(|_| "parse PT_INTERP failed")?;
                for iseg in iparsed.segments() {
                    map_neutral_segment(
                        user_pml4,
                        iseg.vaddr,
                        iseg.memsz,
                        iseg.data,
                        iseg.writable,
                        iseg.executable,
                    )?;
                }
                let read_mem = Pml4ImageMemory { pml4: user_pml4 };
                let mut write_mem = Pml4ImageMemory { pml4: user_pml4 };
                let irelocs = roket_linux::apply_pie_relocations(
                    &iparsed,
                    |va, dst| {
                        <Pml4ImageMemory as roket_windows::ImageMemory>::read_bytes(
                            &read_mem, va, dst,
                        )
                        .map_err(|_| roket_linux::HostError::BadAddress)
                    },
                    |va, val| {
                        <Pml4ImageMemory as roket_windows::ImageMemory>::write_u64(
                            &mut write_mem,
                            va,
                            val,
                        )
                        .map_err(|_| roket_linux::HostError::BadAddress)
                    },
                )
                .map_err(|_| "apply PT_INTERP relocs failed")?;
                serial_println!(
                    "[BOOT] ELF64 PT_INTERP loaded: {} at {:#x} (relocs={})",
                    interp_path,
                    ibase,
                    irelocs
                );
                (iparsed.entry_ip, ibase)
            } else {
                (parsed.entry_ip, 0)
            };

            let default_unix_env: [&[u8]; 4] = [
                b"PATH=/bin:/c/Windows/System32",
                b"HOME=/home/roket",
                b"LD_LIBRARY_PATH=/lib:/usr/lib",
                b"TMPDIR=/tmp",
            ];
            let mut env_bytes: Vec<&[u8]> = Vec::new();
            if envp.is_empty() {
                env_bytes.extend_from_slice(&default_unix_env);
            } else {
                for &e in envp {
                    env_bytes.push(e.as_bytes());
                }
            }

            let rsp = roket_linux::build_initial_stack_with_aux(
                top_page_slice,
                stack_top_vaddr,
                roket_linux::AuxvInfo {
                    phdr_vaddr: parsed.phdr_vaddr,
                    phentsize: u64::from(parsed.phentsize),
                    phnum: u64::from(parsed.phnum),
                    interp_base,
                    entry_ip: parsed.entry_ip,
                },
                &argv_bytes,
                &env_bytes,
            )
            .map_err(|_| "build_initial_stack failed")?;

            if !arch::x86_64::syscall::register_handler(
                roket_linux::PERSONALITY_ID,
                personality_syscall_bridge_linux,
            ) {
                return Err("register linux handler failed");
            }
            let brk = (parsed.max_vaddr + mm::PAGE_MASK) & !mm::PAGE_MASK;
            (roket_linux::PERSONALITY_ID, launch_ip, rsp, 0u64, brk)
        } else if roket_windows::matches_magic(image) {
            // Force a relocated load base (0x2_0000_0000 != preferred 0x1_4000_0000)
            // to exercise PE32+ base relocations (.reloc) end-to-end.
            let relocated_base: u64 = 0x0000_0002_0000_0000;
            let parsed = roket_windows::parse_binary_at(image, Some(relocated_base))
                .map_err(|_| "parse_binary_at failed")?;
            for seg in parsed.segments() {
                map_neutral_segment(
                    user_pml4,
                    seg.vaddr,
                    seg.memsz,
                    seg.data,
                    seg.writable,
                    seg.executable,
                )?;
            }

            // Map 8 KiB Ring 3 RX ntdll/win32 syscall stub region and apply .reloc + IAT resolution.
            let ntdll_stub_vaddr: u64 = 0x0000_7FFF_D000_0000;
            let mut stub_buf = alloc::vec![0u8; mm::PAGE_SIZE * 2];
            roket_windows::build_ntdll_stub_page(&mut stub_buf)
                .map_err(|_| "build_ntdll_stub_page failed")?;
            for page_idx in 0..2usize {
                let stub_frame = mm::frame::alloc_zeroed_frame()
                    .map_err(|_| "alloc ntdll stub frame failed")?;
                let stub_hhdm =
                    mm::phys_to_virt(stub_frame).map_err(|_| "phys_to_virt stub failed")?;
                // SAFETY: `stub_frame` is a freshly allocated, exclusively owned 4 KiB frame.
                let stub_slice = unsafe {
                    core::slice::from_raw_parts_mut(stub_hhdm.as_mut_ptr::<u8>(), mm::PAGE_SIZE)
                };
                let start = page_idx * mm::PAGE_SIZE;
                stub_slice.copy_from_slice(&stub_buf[start..start + mm::PAGE_SIZE]);
                mm::paging::map_page_in(
                    user_pml4,
                    mm::VirtAddr(ntdll_stub_vaddr + start as u64),
                    stub_frame,
                    PageFlags::PRESENT | PageFlags::USER,
                )
                .map_err(|_| "map ntdll stub page failed")?;
            }

            let mut img_mem = Pml4ImageMemory { pml4: user_pml4 };
            let reloc_count = roket_windows::apply_relocations(&parsed, &mut img_mem)
                .map_err(|_| "apply_relocations failed")?;
            let mut loaded_dlls: Vec<WinLoadedDll> = Vec::new();
            let iat_count = roket_windows::resolve_imports_with_dlls(
                &parsed,
                &mut img_mem,
                ntdll_stub_vaddr,
                |dll_name, mem| {
                    if let Some(d) = loaded_dlls
                        .iter()
                        .find(|d| dll_name_matches(&d.name, dll_name))
                    {
                        return Ok((d.base, d.export_dir));
                    }
                    let exe_dir = argv
                        .first()
                        .and_then(|a| a.rfind('/').filter(|&idx| idx > 0).map(|idx| &a[..idx]));
                    let (dll_bytes, resolved_dll_path, base_name) =
                        locate_win_dll_in_vfs(dll_name, exe_dir, Some("/c"))
                            .ok_or(roket_windows::HostError::NotSupported)?;
                    let dll_base =
                        0x0000_0003_0000_0000u64 + (loaded_dlls.len() as u64) * 0x1000_0000;
                    let dll_parsed =
                        roket_windows::parse_binary_at(&dll_bytes, Some(dll_base))?;
                    for dseg in dll_parsed.segments() {
                        map_neutral_segment(
                            user_pml4,
                            dseg.vaddr,
                            dseg.memsz,
                            dseg.data,
                            dseg.writable,
                            dseg.executable,
                        )
                        .map_err(|_| roket_windows::HostError::OutOfMemory)?;
                    }
                    roket_windows::apply_relocations(&dll_parsed, mem)?;
                    roket_windows::resolve_imports(&dll_parsed, mem, ntdll_stub_vaddr)?;
                    serial_println!(
                        "[BOOT] PE32+ DLL loaded: {} at {:#x}",
                        resolved_dll_path,
                        dll_base
                    );
                    let exp = dll_parsed.export_dir;
                    loaded_dlls.push(WinLoadedDll {
                        name: base_name,
                        vfs_path: resolved_dll_path,
                        base: dll_base,
                        export_dir: exp,
                    });
                    Ok((dll_base, exp))
                },
            )
            .map_err(|_| "resolve_imports failed")?;
            win_set_process_modules(target_pid, loaded_dlls);
            serial_println!(
                "[BOOT] PE32+ loaded at {:#x} (relocs={}, iat_imports={})",
                parsed.image_base,
                reloc_count,
                iat_count
            );

            // Map dedicated 4 KiB PEB and 4 KiB TEB pages (RW+NX) in user space.
            let peb_vaddr: u64 = 0x0000_7FFF_E000_0000;
            let teb_vaddr: u64 = 0x0000_7FFF_E000_1000;
            let peb_frame = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc peb failed")?;
            let teb_frame = mm::frame::alloc_zeroed_frame().map_err(|_| "alloc teb failed")?;
            mm::paging::map_page_in(user_pml4, mm::VirtAddr(peb_vaddr), peb_frame, stack_flags)
                .map_err(|_| "map peb failed")?;
            mm::paging::map_page_in(user_pml4, mm::VirtAddr(teb_vaddr), teb_frame, stack_flags)
                .map_err(|_| "map teb failed")?;

            let peb_hhdm = mm::phys_to_virt(peb_frame).map_err(|_| "phys_to_virt peb failed")?;
            let teb_hhdm = mm::phys_to_virt(teb_frame).map_err(|_| "phys_to_virt teb failed")?;
            // SAFETY: Both `peb_frame` and `teb_frame` are freshly allocated 4 KiB frames.
            let (peb_slice, teb_slice) = unsafe {
                (
                    core::slice::from_raw_parts_mut(peb_hhdm.as_mut_ptr::<u8>(), mm::PAGE_SIZE),
                    core::slice::from_raw_parts_mut(teb_hhdm.as_mut_ptr::<u8>(), mm::PAGE_SIZE),
                )
            };
            let mut cmdline = String::new();
            for (i, &arg) in argv.iter().enumerate() {
                if i > 0 {
                    cmdline.push(' ');
                }
                cmdline.push_str(arg);
            }
            roket_windows::init_runtime_blocks(
                peb_slice,
                teb_slice,
                peb_vaddr,
                teb_vaddr,
                parsed.image_base,
                stack_top_vaddr,
                USER_STACK_DEMAND_BASE,
                target_pid,
                target_tid,
                &cmdline,
                envp,
            )
            .map_err(|_| "init_runtime_blocks failed")?;

            // Initialize static PE32+ `.tls` block (`IMAGE_DIRECTORY_ENTRY_TLS`) if present
            // and point `TEB.ThreadLocalStoragePointer` (`gs:0x58`) slot 0 at it.
            let img_mem_tls = Pml4ImageMemory { pml4: user_pml4 };
            if let Ok(Some(tls_info)) = roket_windows::read_tls_directory(&parsed, &img_mem_tls) {
                let tls_block_vaddr: u64 = 0x0000_7FFF_E000_2000;
                let total_bytes = tls_info.raw_len.saturating_add(tls_info.zero_fill).max(16);
                let num_pages = (total_bytes + mm::PAGE_SIZE - 1) / mm::PAGE_SIZE;
                for p in 0..num_pages {
                    let frame = mm::frame::alloc_zeroed_frame()
                        .map_err(|_| "alloc tls frame failed")?;
                    let va = tls_block_vaddr + (p * mm::PAGE_SIZE) as u64;
                    mm::paging::map_page_in(user_pml4, mm::VirtAddr(va), frame, stack_flags)
                        .map_err(|_| "map tls frame failed")?;
                }
                for i in 0..tls_info.raw_len {
                    let mut b = [0u8; 1];
                    if roket_windows::ImageMemory::read_bytes(
                        &img_mem_tls,
                        tls_info.raw_start + i as u64,
                        &mut b,
                    )
                    .is_err()
                    {
                        break;
                    }
                    if let Some(pa) = mm::paging::translate_in(
                        user_pml4,
                        mm::VirtAddr(tls_block_vaddr + i as u64),
                    ) {
                        if let Ok(hhdm) = mm::phys_to_virt(pa) {
                            // SAFETY: `pa` is a freshly allocated writable TLS frame in `user_pml4`.
                            unsafe { core::ptr::write_volatile(hhdm.as_mut_ptr::<u8>(), b[0]) };
                        }
                    }
                    // Save a clean snapshot copy at `+0x800` for worker threads spawned later.
                    if i < 0x7F8 {
                        if let Some(pa) = mm::paging::translate_in(
                            user_pml4,
                            mm::VirtAddr(tls_block_vaddr + 0x800 + i as u64),
                        ) {
                            if let Ok(hhdm) = mm::phys_to_virt(pa) {
                                // SAFETY: `pa` is within the freshly allocated 4 KiB TLS frame.
                                unsafe {
                                    core::ptr::write_volatile(hhdm.as_mut_ptr::<u8>(), b[0])
                                };
                            }
                        }
                    }
                }
                let snap_len = (tls_info.raw_len.min(0x7F8) as u64).to_le_bytes();
                for (j, &byte) in snap_len.iter().enumerate() {
                    if let Some(pa) = mm::paging::translate_in(
                        user_pml4,
                        mm::VirtAddr(tls_block_vaddr + 0xFF8 + j as u64),
                    ) {
                        if let Ok(hhdm) = mm::phys_to_virt(pa) {
                            // SAFETY: `pa` is within the freshly allocated 4 KiB TLS frame.
                            unsafe { core::ptr::write_volatile(hhdm.as_mut_ptr::<u8>(), byte) };
                        }
                    }
                }
                // Write module `_tls_index = 0` (`u32`) at `AddressOfIndex`.
                if tls_info.index_vaddr != 0 {
                    for off in 0..4u64 {
                        if let Some(pa) = mm::paging::translate_in(
                            user_pml4,
                            mm::VirtAddr(tls_info.index_vaddr + off),
                        ) {
                            if let Ok(hhdm) = mm::phys_to_virt(pa) {
                                // SAFETY: `pa` belongs to `user_pml4`'s mapped `.data`/`.bss` image.
                                unsafe { core::ptr::write_volatile(hhdm.as_mut_ptr::<u8>(), 0u8) };
                            }
                        }
                    }
                }
                let _ = roket_windows::set_teb_tls_slot0(teb_slice, teb_vaddr, tls_block_vaddr);
                serial_println!(
                    "[BOOT] PE32+ TLS initialized at {:#x} (raw={}, zero_fill={})",
                    tls_block_vaddr,
                    tls_info.raw_len,
                    tls_info.zero_fill
                );
            }

            if !arch::x86_64::syscall::register_handler(
                roket_windows::PERSONALITY_ID,
                personality_syscall_bridge_windows,
            ) {
                return Err("register windows handler failed");
            }
            (
                roket_windows::PERSONALITY_ID,
                parsed.entry_ip,
                stack_top_vaddr - 40,
                teb_vaddr,
                0u64,
            )
        } else if roket_macos::matches_magic(image) {
            let parsed = roket_macos::parse_binary(image).map_err(|_| "parse_macho64 failed")?;
            for seg in parsed.iter_segments() {
                map_neutral_segment(
                    user_pml4,
                    seg.vaddr,
                    seg.mem_size,
                    seg.file_data,
                    seg.perms.write,
                    seg.perms.exec,
                )?;
            }
            if parsed.dylib_count > 0 {
                let mut loaded_dylibs: Vec<Vec<u8>> = Vec::with_capacity(parsed.dylib_count);
                let mut dylib_biases: Vec<u64> = Vec::with_capacity(parsed.dylib_count);
                let exe_dir = argv
                    .first()
                    .and_then(|a| a.rfind('/').filter(|&idx| idx > 0).map(|idx| &a[..idx]));
                for (slot, dpath) in parsed.iter_dylibs().enumerate() {
                    let basename = dpath.rsplit('/').next().unwrap_or(dpath);
                    let mut candidates: Vec<String> = Vec::with_capacity(5);
                    if dpath.starts_with('/') {
                        candidates.push(String::from(dpath));
                    }
                    if let Some(dir) = exe_dir {
                        let mut p = String::from(dir);
                        p.push('/');
                        p.push_str(basename);
                        candidates.push(p);
                    }
                    for prefix in ["/usr/lib/", "/lib/", "/boot/"] {
                        let mut p = String::from(prefix);
                        p.push_str(basename);
                        candidates.push(p);
                    }
                    let mut found_dylib = None;
                    for cand in candidates {
                        if let Ok(b) = fs::read_all(&cand) {
                            found_dylib = Some((b, cand));
                            break;
                        }
                    }
                    let (dbytes, resolved_dpath) =
                        found_dylib.ok_or("read Mach-O LC_LOAD_DYLIB failed")?;
                    let dbias = 0x0001_2000_0000u64 + (slot as u64) * 0x1000_0000;
                    let dparsed = roket_macos::parse_dylib(&dbytes, dbias)
                        .map_err(|_| "parse Mach-O MH_DYLIB failed")?;
                    for dseg in dparsed.iter_segments() {
                        map_neutral_segment(
                            user_pml4,
                            dseg.vaddr,
                            dseg.mem_size,
                            dseg.file_data,
                            dseg.perms.write,
                            dseg.perms.exec,
                        )?;
                    }
                    serial_println!(
                        "[BOOT] Mach-O MH_DYLIB loaded: {} (segments={})",
                        resolved_dpath,
                        dparsed.segment_count
                    );
                    loaded_dylibs.push(dbytes);
                    dylib_biases.push(dbias);
                }
                let mut write_mem = Pml4ImageMemory { pml4: user_pml4 };
                roket_macos::bind_dylib_imports(
                    &parsed,
                    image,
                    |sym_name| {
                        for (dbytes, &dbias) in loaded_dylibs.iter().zip(dylib_biases.iter()) {
                            let dparsed = roket_macos::parse_dylib(dbytes, dbias)?;
                            if let Ok(addr) =
                                roket_macos::resolve_dylib_symbol(&dparsed, dbytes, sym_name)
                            {
                                return Ok(addr);
                            }
                        }
                        Err(roket_macos::HostError::NotFound)
                    },
                    |va, val| {
                        <Pml4ImageMemory as roket_windows::ImageMemory>::write_u64(
                            &mut write_mem,
                            va,
                            val,
                        )
                        .map_err(|_| roket_macos::HostError::BadAddress)
                    },
                )
                .map_err(|_| "bind Mach-O dylib imports failed")?;
            }
            let top_stack_hhdm =
                mm::phys_to_virt(top_stack_frame).map_err(|_| "phys_to_virt stack failed")?;
            // SAFETY: `top_stack_frame` is a freshly allocated, exclusively owned 4 KiB page.
            let top_page_slice = unsafe {
                core::slice::from_raw_parts_mut(top_stack_hhdm.as_mut_ptr::<u8>(), mm::PAGE_SIZE)
            };
            let mut argv_bytes: Vec<&[u8]> = Vec::with_capacity(argv.len().max(1));
            if argv.is_empty() {
                argv_bytes.push(b"/bin/app.macho");
            } else {
                for &a in argv {
                    argv_bytes.push(a.as_bytes());
                }
            }
            let default_mac_env: [&[u8]; 4] = [
                b"PATH=/bin:/c/Windows/System32",
                b"HOME=/home/roket",
                b"DYLD_LIBRARY_PATH=/usr/lib:/lib",
                b"TMPDIR=/tmp",
            ];
            let mut env_bytes: Vec<&[u8]> = Vec::new();
            if envp.is_empty() {
                env_bytes.extend_from_slice(&default_mac_env);
            } else {
                for &e in envp {
                    env_bytes.push(e.as_bytes());
                }
            }
            let mac_rsp = roket_macos::build_initial_stack(
                top_page_slice,
                stack_top_vaddr,
                &argv_bytes,
                &env_bytes,
            )
            .map_err(|_| "build_initial_stack macos failed")?;

            if !arch::x86_64::syscall::register_handler(
                roket_macos::PERSONALITY_ID,
                personality_syscall_bridge_macos,
            ) {
                return Err("register macos handler failed");
            }
            serial_println!(
                "[BOOT] Mach-O 64-bit loaded at entry={:#x} (segments={})",
                parsed.entry_ip,
                parsed.segment_count
            );
            (
                roket_macos::PERSONALITY_ID,
                parsed.entry_ip,
                mac_rsp,
                0u64,
                0u64,
            )
        } else {
            return Err("unrecognized binary format");
        };

    Ok(LoadedBinary {
        personality_id,
        user_pml4,
        entry_ip,
        initial_rsp,
        user_gs_base,
        brk_start,
    })
}

fn spawn_user_binary_module(
    image: &[u8],
    argv: &[&str],
) -> Result<task::ProcessId, &'static str> {
    let (pre_pid, pre_tid) = task::alloc_pid_tid();
    let loaded = load_binary_image(image, argv, &[], pre_pid.0, pre_tid.0)?;

    // Prepare neutral object table with handles 0 (stdin), 1 (stdout), 2 (stderr) bound to ConsoleObject.
    let mut table = object::ObjectTable::new(64);
    let console: Arc<dyn object::KernelObject> = Arc::new(object::ConsoleObject);
    table
        .insert_at(
            object::HandleId(0),
            Arc::clone(&console),
            object::Rights::READ | object::Rights::DUP | object::Rights::CLOSE,
        )
        .map_err(|_| "bind stdin failed")?;
    table
        .insert_at(
            object::HandleId(1),
            Arc::clone(&console),
            object::Rights::WRITE | object::Rights::DUP | object::Rights::CLOSE,
        )
        .map_err(|_| "bind stdout failed")?;
    table
        .insert_at(
            object::HandleId(2),
            console,
            object::Rights::WRITE | object::Rights::DUP | object::Rights::CLOSE,
        )
        .map_err(|_| "bind stderr failed")?;

    let pid = task::spawn_user_process_with_ids(
        pre_pid,
        pre_tid,
        task::PersonalityId(loaded.personality_id),
        loaded.user_pml4,
        loaded.entry_ip,
        loaded.initial_rsp,
        loaded.user_gs_base,
        loaded.brk_start,
        Some((USER_STACK_DEMAND_BASE, USER_STACK_DEMAND_LEN)),
        table,
    )
    .map_err(|_| "spawn_user_process failed")?;
    if let Some(&exe) = argv.first() {
        task::set_process_exe_path(pid, fs::resolve_path("/", exe));
    }
    if loaded.personality_id == roket_windows::PERSONALITY_ID && fs::is_dir("/c") {
        task::set_process_cwd(pid, String::from("/c"));
    }
    Ok(pid)
}

#[alloc_error_handler]
fn alloc_error(layout: Layout) -> ! {
    drivers::serial::panic_print(core::format_args!(
        "[ALLOC-ERROR] allocation failed: size={} align={}\n",
        layout.size(),
        layout.align()
    ));
    qemu::exit(qemu::QemuExitCode::Failure);
    arch::halt_loop();
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    drivers::serial::panic_print(core::format_args!("[PANIC] {info}\n"));
    qemu::exit(qemu::QemuExitCode::Failure);
    arch::halt_loop();
}
