---
description: Compilar el kernel, construir la imagen booteable, ejecutar QEMU headless con timeout y validar el marcador esperado por serial.
---

# Workflow: `/boot-check`

Verifica de punta a punta que el núcleo compila, arranca en QEMU headless y emite el marcador serial esperado.

## Pasos

1. **Compilar el núcleo bare-metal**:
   ```bash
   cargo build --target x86_64-unknown-none -p roket-kernel
   ```
   Si hay cambios en `subsystems/` o tests de layout de host, correr también los unit tests de layout (`size_of` / `offset_of!`).

2. **Construir la imagen booteable (ISO/FAT32 + Limine/UEFI)**:
   Ejecutar el script de empaquetado del proyecto (cuando exista en `scripts/`):
   ```bash
   ./scripts/build-image.sh
   ```

3. **Ejecutar QEMU headless con timeout y capturar salida serial**:
   ```bash
   timeout 15s ./scripts/run-qemu.sh --headless | tee /tmp/roket-boot.log
   ```
   *(Equivalente base: `timeout 15s qemu-system-x86_64 -machine q35 -m 256M -no-reboot -serial stdio -display none ...`)*

4. **Validar salida serial**:
   - Confirmar presencia del marcador esperado (por ejemplo `[BOOT] OK` o `[TEST:...] PASS`) en `/tmp/roket-boot.log`.
   - Confirmar ausencia de `PANIC`, `#PF`, `#GP`, `#DF` o corte por timeout sin alcanzar el marcador.
   - **Si falla o crashea**: detenerse y ejecutar `/triage-crash` antes de editar código.
