# Especificación: Soporte SMP Multi-Core (`x86_64`)

## 1. Objetivo
Arrancar todos los **Application Processors (APs)** descubiertos por el protocolo **Limine MP (`MpRequest`)** en QEMU (`-smp 4`), inicializar estructuras `CpuLocal` por núcleo (GDT, TSS, IST `#DF`/`#NMI`, `GS_BASE`, temporizador LAPIC independiente a 100 Hz) e implementar **IPIs (Inter-Processor Interrupts)** reales vía LAPIC ICR (`0x300`/`0x310`) para `TLB shootdown` y `reschedule`.

## 2. Estructuras `CpuLocal` y vectores IPI
- `MAX_CPUS = 8`.
- `#[repr(C, align(64))] pub struct CpuLocal` (los primeros 16 bytes coinciden con `syscall_entry`):
  - `+0`: `kernel_rsp: u64`
  - `+8`: `user_rsp: u64`
  - `+16`: `cpu_id: u32`
  - `+20`: `lapic_id: u32`
  - contadores atómicos: `irq_ticks`, `ipi_resched`, `ipi_tlb`, `online`.
- Registros LAPIC ICR:
  - `REG_ICR_LOW = 0x300`
  - `REG_ICR_HIGH = 0x310`
- Vectores IDT reservados:
  - `TIMER_VECTOR = 32` (BSP + cada AP a ~100 Hz)
  - `IPI_RESCHEDULE_VECTOR = 48`
  - `IPI_TLB_SHOOTDOWN_VECTOR = 49` (recarga `CR3` local e incrementa ACK atómico)

## 3. Secuencia de arranque AP (`ap_entry`)
1. Cargar `CR3` del núcleo (idéntico al BSP).
2. Activar `SSE2` (`CR0`/`CR4`).
3. Cargar GDT + TSS + pilas IST propias del AP (`gdt::init_ap(cpu_id)`).
4. Cargar la IDT compartida (`idt::load()`).
5. Configurar `IA32_GS_BASE` y `IA32_KERNEL_GS_BASE` con la dirección del `CpuLocal` del AP.
6. Inicializar LAPIC del AP (`apic::init_ap(ticks_per_10ms)`) con temporizador periódico en vector `32`.
7. Marcar `online = true` e incrementar `ONLINE_CPUS` (`Release`).
8. Habilitar interrupciones (`sti`) y entrar al bucle `hlt` atendiendo IRQs e IPIs.

## 4. Verificación
- Arranque en QEMU con `-smp 4`:
  - `[BOOT] SMP initialized: 4/4 CPUs online (bsp_lapic=0)`
  - `[TEST:smp-ipi] PASS (cpus=4, tlb_acks=3, resched_acks=3, ap_ticks>0)`
- `/proc/cpuinfo` refleja dinámicamente el número real de CPUs online (`smp::online_cpus()`).
