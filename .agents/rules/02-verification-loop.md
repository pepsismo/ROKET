---
trigger: always_on
description: Bucle obligatorio de verificación en QEMU headless con timeout y disciplina estricta de diagnóstico de crashes antes de editar código.
---

# Reglas del Bucle de Verificación y Triage

## 1. Verificación obligatoria en QEMU headless
- Ningún cambio en `kernel/`, cargadores binarios (`subsystems/`) o scripts de imagen se considera terminado hasta:
  1. Compilar sin errores el núcleo y el artefacto booteable.
  2. Ejecutar una prueba automatizada en QEMU con timeout estricto y salida serial capturada:
     ```bash
     timeout 15s qemu-system-x86_64 ... -serial stdio -display none
     ```
  3. Verificar explícitamente el marcador esperado en la salida serial (por ejemplo `[BOOT] OK` o `[TEST:<nombre>] PASS`) y confirmar ausencia de panics o resets inesperados.
- Si una prueba falla o excede el timeout, el cambio **no** está completo.

## 2. Protocolo ante *triple fault*, *page fault* o excepción inesperada
- **Prohibido adivinar cambios al azar** ni modificar código a ciegas tras un crash.
- Antes de proponer o aplicar cualquier fix, ejecutar obligatoriamente diagnóstico determinístico:
  1. Reproducir con `-d int,cpu_reset -no-reboot -no-shutdown` (y/o GDB en `localhost:1234`).
  2. Capturar como mínimo: vector de interrupción, `RIP`, `RSP`, `CR2`, `CR3` y `error code` (decodificando bits `P/W/U/R/I` en `#PF`).
  3. Resolver la dirección exacta de `RIP` (y frames del stack si aplica) a archivo y línea fuente con `addr2line -e <kernel.elf> -f -i -C <RIP>` (o `llvm-addr2line`).
  4. Identificar la causa raíz concreta a partir de esa evidencia antes de tocar el código.
