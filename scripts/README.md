# `scripts/`

Scripts de automatización para compilación, empaquetado de imagen booteable (ISO/FAT32 con Limine/UEFI) y ejecución de pruebas headless en QEMU.

## Convenciones
- Todas las corridas de QEMU para verificación automatizada deben usar `timeout`, `-serial stdio -display none` y validar marcadores determinísticos en la salida serial.
- Los scripts deben fallar con código de salida distinto de cero ante cualquier error (`set -euo pipefail`).
