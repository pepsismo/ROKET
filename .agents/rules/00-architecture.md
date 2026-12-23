---
trigger: always_on
description: Aislamiento de arquitectura multipersonalidad, prioridad de dispositivos VirtIO/COM1 y requisito de especificación previa en docs/specs/.
---

# Reglas de Arquitectura Multipersonalidad

## 1. Aislamiento estricto del núcleo (`kernel/` vs `subsystems/`)
- El código dentro de `kernel/` **jamás** puede importar, depender ni acoplarse a tipos, constantes, errores o estructuras específicas de Linux (`ELF`, `errno`, `stat`), Windows (`PE`, `TEB`, `PEB`, `NTSTATUS`, `HANDLE`) o macOS (`Mach-O`, Mach traps, BSD structs).
- Toda lógica de formato binario, tabla de syscalls y traducción de ABI vive exclusivamente en `subsystems/{linux,windows,macos}/`.
- `kernel/` expone únicamente primitivas neutras (procesos, hilos, VMA/espacios de direcciones, tabla unificada de objetos/handles, IPC, sincronización, I/O de bloques/red/consola). Las personalidades traducen hacia y desde estas primitivas sin duplicar estado del núcleo.

## 2. Prioridad de hardware y logging
- Priorizar siempre dispositivos paravirtualizados **`VirtIO`** (`virtio-blk`, `virtio-net`, `virtio-gpu`, `virtio-console`) antes que controladores legacy (IDE, e1000, AHCI, VGA compleja).
- Usar el puerto serial **`COM1` (`0x3F8`)** como canal primario y determinístico de logging, trazas de arranque y marcadores de prueba automatizada.

## 3. Especificación obligatoria previa a la implementación
- Antes de implementar cualquier syscall, load command o estructura interna de Linux, Windows o macOS, debe existir una especificación breve y verificada en `docs/specs/`.
- Si una firma, offset o flag no está verificado contra fuentes de referencia (Wine, ReactOS, Linux, Darling, XNU) o ingeniería inversa (Ghidra), documentarlo como abierto y verificarlo antes de escribir código.
