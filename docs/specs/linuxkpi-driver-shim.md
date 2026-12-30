# LinuxKPI Kernel Driver Compatibility Shim (`docs/specs/linuxkpi-driver-shim.md`)

Status: **Implemented / Verified** (FreeBSD-style kernel driver KPI layer for `roket`).

## 1. Architecture Boundary

- `kernel/src/drivers/driver_host.rs` provides a strictly **ABI-neutral** `DriverHost` implementation (`KernelDriverHost`). It contains zero Linux types, constants, or `errno` values.
- `subsystems/linuxkpi/` (`roket-linuxkpi`) owns all Linux C-ABI types (`#[repr(C)]`), `extern "C"` symbols (`#[unsafe(no_mangle)]`), `<linux/*.h>` headers, freestanding `printk`, and built-in C drivers compiled via `build.rs`.
- Dedicated MMIO virtual window: `DRIVER_HOST_MMIO_BASE = 0xFFFF_A900_0000_0000` (mapped `PRESENT | WRITABLE | WRITE_THROUGH | NO_CACHE | NO_EXECUTE`).

## 2. Neutral `DriverHost` Primitives

- **Memory**: `alloc_bytes(size, align)`, `dealloc_bytes(ptr, size, align)`
- **DMA**: `alloc_dma_pages(page_count) -> Option<(usize, u64)>`, `free_dma_pages(phys, page_count)`
- **MMIO**: `map_mmio(phys, len) -> Option<usize>`, `unmap_mmio(virt, len)`
- **PCI**: `pci_enumerate()`, `pci_read_cfg_{u8,u16,u32}`, `pci_write_cfg_{u8,u16,u32}`, `pci_enable_bus_master`, `pci_read_bar(bus, dev, func, bar) -> Option<(u64, u64)>`
- **IRQs & Sync**: `irq_save_disable() -> u64`, `irq_restore(flags)`, `register_irq(irq, handler, dev_id)`, `unregister_irq(irq, dev_id)`
- **Time**: `monotonic_ms() -> u64`, `busy_wait_us(us)`
- **Firmware**: `load_firmware(name: &str) -> Option<Vec<u8>>`
- **Logging**: `log_str(s: &str)`

## 3. LinuxKPI C-ABI Surface (`<linux/*.h>`)

| Subsystem | Header | Exported Symbols / Helpers |
| --- | --- | --- |
| Types & Errors | `types.h`, `errno.h` | `u8..u64`, `s8..s64`, `dma_addr_t`, `gfp_t`, `bool`, `EINVAL`, `ENOMEM`, `ENOENT`, `ENODEV`, `EBUSY`, `EIO` |
| Logging | `printk.h` | `printk`, `pr_info`, `pr_warn`, `pr_err`, `dev_info`, `dev_err`, `roket_lkpi_log_bytes` |
| Memory | `slab.h` | `kmalloc`, `kzalloc`, `kcalloc`, `kfree` (16-byte aligned size header) |
| MMIO | `io.h` | `ioremap`, `iounmap`, `readb/w/l/q`, `writeb/w/l/q` |
| DMA | `dma-mapping.h` | `dma_alloc_coherent`, `dma_free_coherent`, `dma_set_mask_and_coherent` |
| PCI | `pci.h` | `struct pci_device_id`, `struct pci_dev`, `struct pci_driver`, `pci_register_driver`, `pci_unregister_driver`, `pci_enable_device`, `pci_disable_device`, `pci_set_master`, `pci_iomap`, `pci_iounmap`, `pci_resource_start`, `pci_resource_len`, `pci_read_config_{byte,word,dword}`, `pci_write_config_{byte,word,dword}`, `pci_set_drvdata`, `pci_get_drvdata` |
| Sync | `spinlock.h` | `spinlock_t`, `spin_lock_init`, `spin_lock_irqsave`, `spin_unlock_irqrestore`, `struct mutex`, `mutex_init`, `mutex_lock`, `mutex_unlock` |
| Time | `delay.h` | `HZ=100`, `jiffies`, `udelay`, `mdelay`, `msleep` |
| Interrupts | `interrupt.h` | `irqreturn_t`, `IRQ_NONE`, `IRQ_HANDLED`, `request_irq`, `free_irq` |
| Firmware | `firmware.h` | `struct firmware`, `request_firmware`, `release_firmware` |
| Workqueues | `workqueue.h` | `struct work_struct`, `INIT_WORK`, `schedule_work`, `flush_work` |
| Module | `module.h` | `MODULE_LICENSE`, `MODULE_AUTHOR`, `MODULE_DESCRIPTION`, `module_init`, `module_exit` |

## 4. Built-in C Self-Test Driver

`subsystems/linuxkpi/drivers/lkpi_selftest_drv.c` is compiled as freestanding `x86_64` kernel C code (`-ffreestanding -mcmodel=kernel -mno-red-zone -mno-sse -mno-sse2 -mno-mmx -fno-pic -fno-pie -fno-stack-protector`), archived into `liblkpi_drivers.a`, and linked statically into `roket-kernel`. It binds read-only to the PCI Host Bridge (`class 0x060000`) and validates config reads, `kzalloc`/`kfree`, coherent DMA, spinlocks/mutexes, `jiffies`/`udelay`, workqueues, `request_firmware` (`-ENOENT`), and `drvdata`, printing:

```text
[TEST:linuxkpi] PASS (c-pci-driver+kmalloc+dma+spinlock+workqueue+fw)
```
