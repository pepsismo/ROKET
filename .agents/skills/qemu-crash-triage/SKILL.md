---
name: qemu-crash-triage
description: >-
  Use whenever the kernel, bootloader, or userland test binary triggers a
  triple fault, page fault (#PF), general protection fault (#GP), double fault
  (#DF), hang, or unexpected reboot in QEMU. Covers headless QEMU diagnostics,
  GDB attachment on localhost:1234, register/CR/GS_BASE inspection, #PF error
  code decoding, and addr2line source mapping.
---

# Triage Determinístico de Crashes en QEMU + GDB

Procedimiento obligatorio ante cualquier excepción, *page fault*, *triple fault* o cuelgue. **Nunca adivinar cambios de código antes de completar los pasos 1–4.**

## Paso 1: Reproducir en modo headless capturando excepciones y resets
Ejecutar QEMU sin reinicio automático y con log de interrupciones/resets:
```bash
timeout 15s qemu-system-x86_64 \
  -machine q35 -m 256M -no-reboot -no-shutdown \
  -serial stdio -display none \
  -d int,cpu_reset,guest_errors -D /tmp/qemu-crash.log \
  <flags-de-imagen-y-ovmf>
```
Extraer la primera excepción relevante (ignorar la cascada posterior del *triple fault*):
```bash
grep -E "check_exception|Servicing hardware INT|CPU Reset|RIP=|CR2=|CR3=" /tmp/qemu-crash.log | head -n 40
```
> Clave: en un *triple fault*, el fallo real casi siempre es la **primera** excepción (`v=0e` `#PF`, `v=0d` `#GP`, `v=06` `#UD`) que luego provoca `#DF` (`v=08`) y `CPU Reset`.

## Paso 2: Resolver `RIP` a archivo y línea fuente
Con el `RIP` capturado y el ELF del kernel con símbolos de debug (`kernel.elf`):
```bash
addr2line -e <ruta/al/kernel.elf> -f -i -C <RIP>
# Alternativa LLVM:
llvm-addr2line -e <ruta/al/kernel.elf> -f -i -C <RIP>
# Contexto de instrucciones alrededor de RIP:
llvm-objdump -d --source --start-address=<RIP-0x20> --stop-address=<RIP+0x20> <ruta/al/kernel.elf>
```

## Paso 3: Decodificar el código de error de `#PF` (vector `0x0e`)
Cuando ocurra `#PF`, inspeccionar `CR2` (dirección virtual que falló) y los bits del error code `e`:
- **Bit 0 (`P`)**: `0` = página no presente; `1` = violación de protección.
- **Bit 1 (`W`)**: `0` = acceso de lectura; `1` = acceso de escritura.
- **Bit 2 (`U`)**: `0` = modo supervisor (CPL0); `1` = modo usuario (CPL3).
- **Bit 3 (`R`)**: `1` = bit reservado activado en alguna entrada PML4/PDPT/PD/PT.
- **Bit 4 (`I`)**: `1` = instruction fetch (habitualmente página marcada `NX` o no ejecutable).

Patrones frecuentes:
- `CR2 < 0x1000` -> desreferencia de puntero nulo o struct offset sobre `null`.
- `CR2` cerca de `RSP` -> desbordamiento de stack del kernel (verificar IST de `#DF` y tamaño de stack).
- `e = 0x11` (`P=1, I=1`) -> salto a memoria marcada `NX` (p. ej. stack o datos sin permiso `X`).
- `e = 0x05` (`P=1, U=1`) -> acceso de usuario a página solo supervisor (`U/S=0`).

## Paso 4: Inspección interactiva con GDB (`gdbstub` en `localhost:1234`)
Levantar QEMU pausado esperando GDB (`-s -S`):
```bash
qemu-system-x86_64 \
  -machine q35 -m 256M -no-reboot -no-shutdown \
  -serial stdio -display none -s -S \
  <flags-de-imagen-y-ovmf>
```
Conectar en otra terminal o en modo batch (`gdb-multiarch` en Debian/Ubuntu, o `gdb` en Arch/CachyOS donde ya incluye `--enable-targets=all`):
```bash
gdb -ex "set architecture i386:x86-64" \
    -ex "file <ruta/al/kernel.elf>" \
    -ex "target remote localhost:1234" \
    -ex "hbreak *<direccion_o_simbolo>" \
    -ex "continue"
```
Comandos clave dentro de GDB:
```gdb
# Registros generales y segmentos
info registers rax rbx rcx rdx rsi rdi rbp rsp r8 r9 r10 r11 r12 r13 r14 r15 rip eflags cs ss
# Registros de control y bases TLS/TEB
info registers cr0 cr2 cr3 cr4 fs_base gs_base
# Desensamblado en RIP y stack trace
x/12i $rip
x/16gx $rsp
bt 15
```
Para inspeccionar tablas de páginas o registros exactos desde el monitor de QEMU (útil si GDB no muestra un MSR):
- Agregar `-monitor unix:/tmp/qemu-mon.sock,server,nowait` y consultar:
  - `info registers` (muestra `CR0..CR4`, `GDT`, `IDT`, `TR`, `GS`, `FS`, `EFER`)
  - `info mem` / `info tlb` (muestra mapeos activos de paginación)

## Paso 5: Verificación de causa raíz antes de editar
Antes de tocar código, dejar explícitos estos 5 datos:
- [ ] **Vector y error code** de la primera excepción (con bits decodificados si es `#PF` o `#GP`).
- [ ] **`RIP` y archivo:línea** resueltos con `addr2line`.
- [ ] **`CR2` y `CR3`** (si aplica memoria virtual) y `RSP`.
- [ ] **Estado de segmentos** (`CS`, `SS`, `GS_BASE`/`FS_BASE` si ocurrió en transición syscall/TEB).
- [ ] **Hipótesis concreta** explicando exactamente por qué esa instrucción falló con esos registros.
