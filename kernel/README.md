# `kernel/`

Núcleo híbrido/microkernel puro en Rust (`x86_64-unknown-none`, `#![no_std]`, `#![no_main]`), estrictamente agnóstico de ABI externa.

## Responsabilidades
- **HAL `x86_64`**: GDT, IDT, TSS, paginación de 4 niveles (PML4), interrupciones, port I/O, MSR (`FS_BASE`/`GS_BASE`, `SYSCALL`/`SYSRET`), serial `COM1`.
- **Memoria**: frame allocator físico, VMM/VMA, heap del núcleo, transferencia segura con espacio de usuario (`copy_from_user` / `copy_to_user`).
- **Ejecución e IPC**: procesos, hilos, scheduler, sincronización (mutex, eventos, canales) y tabla unificada de objetos/handles internos.
- **Drivers**: prioridad a dispositivos `VirtIO` (`virtio-blk`, `virtio-net`, `virtio-gpu`, `virtio-console`).

> Regla de aislamiento: este directorio **nunca** importa tipos, constantes ni estructuras propias de Linux, Windows o macOS. Toda capa de personalidad reside en `subsystems/`.
