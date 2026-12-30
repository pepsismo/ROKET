# Especificación: `VirtIO-net` por Interrupciones IOAPIC y Cliente HTTP/1.1 `/bin/curl.elf`

## 1. Objetivo
Enrutar las interrupciones de cola PCI de `virtio-net-pci` a través del **IOAPIC** (level-triggered, active-low → vector IDT `45`), limpiar el registro `ISR_CFG` de VirtIO de forma lock-free en el manejador de interrupción, y proveer una utilidad real `/bin/curl.elf` sobre sockets Linux TCP/UDP.

## 2. Contrato de hardware
- **VirtIO PCI `ISR_CFG`** (`cfg_type = 3`): leer el byte de estado `ISR` en el ISR de la CPU reconoce y desactiva la línea PCI `INTx` (`bit 0 = queue interrupt`).
- **PCI Command** (`offset 0x04`): limpiar bit 10 (`Interrupt Disable = 1 << 10`) en `virtio-net-pci`.
- **PCI Interrupt Line** (`offset 0x3C`): GSI asignado por Q35/OVMF; se enruta vía `ioapic::route_irq_level_low(gsi, NET_VECTOR=45, lapic_id)` con bits `REDIR_LEVEL (1 << 15) | REDIR_ACTIVE_LOW (1 << 13)`.
- **Manejador lock-free** (`virtio_net::on_irq()`): sin locks ni asignaciones; lee `NET_ISR_ADDR`, incrementa `NET_IRQS` y marca `NET_RX_PENDING`.

## 3. Contrato CLI de `/bin/curl.elf`
- Origen: `userland/utils/posix/curl.c` (ELF64 PIE `-nostdlib`).
- Uso: `curl [-i|-I] http://<host>[:port][path]`
  - `-i`: incluye cabeceras HTTP + cuerpo.
  - `-I`: muestra únicamente las cabeceras HTTP.
  - Soporta direcciones IPv4 literales y resolución DNS A vía UDP `10.0.2.3:53`.
  - Envía `GET <path> HTTP/1.1\r\nHost: <host>\r\nUser-Agent: roket-curl/0.1\r\nConnection: close\r\n\r\n`.
- Pruebas en `roket-sh --test`:
  - `curl http://10.0.2.100/ | grep roket-tcp-http-ok`
  - `curl -i http://10.0.2.100/ | grep "200 OK"`
