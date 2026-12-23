---
description: Diagnosticar de forma determinística un crash, page fault o triple fault en QEMU usando logs de CPU, addr2line e inspección con GDB.
---

# Workflow: `/triage-crash`

Activar la skill `qemu-crash-triage` y ejecutar esta secuencia **antes** de modificar código tras cualquier excepción, *page fault*, *triple fault* o cuelgue.

## Pasos

1. **Reproducir en QEMU con trazas de excepciones y sin reinicio**:
   ```bash
   timeout 15s qemu-system-x86_64 \
     -machine q35 -m 256M -no-reboot -no-shutdown \
     -serial stdio -display none \
     -d int,cpu_reset,guest_errors -D /tmp/qemu-crash.log \
     <flags-de-imagen-y-ovmf>
   ```

2. **Extraer la primera excepción raíz**:
   ```bash
   grep -E "check_exception|CPU Reset|RIP=|CR2=|CR3=" /tmp/qemu-crash.log | head -n 40
   ```
   Registrar: vector (`v=`), error code (`e=`), `RIP`, `RSP`, `CR2` y `CR3`. Si es `#PF` (`v=0e`), decodificar bits `P/W/U/R/I`.

3. **Mapear `RIP` a código fuente con `addr2line`**:
   ```bash
   addr2line -e <ruta/al/kernel.elf> -f -i -C <RIP>
   llvm-objdump -d --source --start-address=<RIP-0x20> --stop-address=<RIP+0x20> <ruta/al/kernel.elf>
   ```

4. **Inspeccionar estado vivo con GDB si la traza no basta**:
   - Terminal 1 (pausado en gdbstub):
     ```bash
     qemu-system-x86_64 -machine q35 -m 256M -no-reboot -no-shutdown \
       -serial stdio -display none -s -S <flags-de-imagen-y-ovmf>
     ```
   - Terminal 2 (`gdb` en CachyOS/Arch o `gdb-multiarch` en Debian/Ubuntu):
     ```bash
     gdb -ex "set architecture i386:x86-64" \
         -ex "file <ruta/al/kernel.elf>" \
         -ex "target remote localhost:1234" \
         -ex "hbreak *<RIP>" \
         -ex "continue"
     ```
   - Revisar `info registers`, `info registers cr0 cr2 cr3 cr4 fs_base gs_base`, `x/12i $rip`, `x/16gx $rsp` y `bt`.

5. **Formular diagnóstico verificado**:
   Resumir en 3–5 líneas: excepción raíz, archivo:línea exacta y causa comprobada. Recién entonces proponer el fix y validar con `/boot-check`.
