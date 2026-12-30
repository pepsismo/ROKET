# Especificación: Servicios Linux `seatd` y `dbus-daemon` base

Estado: Verificado para implementación en `roket` v0.1.0.

## 1. `seatd` (`/bin/seatd.elf`)
- Socket `AF_UNIX` `SOCK_STREAM`: `/run/seatd.sock`.
- Unidad: `/etc/systemd/system/seatd.service`.
- Protocolo de control:
  - `OPEN <ruta>\n`: abre el dispositivo (`/dev/dri/card0`, `/dev/input/event*`) con `O_RDWR`, responde `OK\n` adjuntando el FD vía `SCM_RIGHTS` (o `ERR\n` si falla).
  - `SHUTDOWN\n`: responde `BYE\n`, elimina `/run/seatd.sock` y sale con código 0.

## 2. `dbus-daemon` (`/bin/dbus-daemon.elf`)
- Socket `AF_UNIX` `SOCK_STREAM`: `/run/dbus/system_bus_socket`.
- Unidad: `/etc/systemd/system/dbus.service`.
- Handshake SASL mínimo (compatible con clientes DBus):
  - `AUTH EXTERNAL...` → `OK 726f6b657464627573\r\n`
  - `BEGIN` → pasa a fase de mensajes del bus.
- Comandos base del bus (texto línea-por-línea):
  - `HELLO` → `:1.1\n` (nombre único asignado).
  - `REQUEST_NAME <nombre>` → registra el nombre en memoria y responde `OK\n`.
  - `LIST_NAMES` → imprime los nombres registrados separados por `\n`.
  - `SHUTDOWN` → responde `BYE\n`, elimina `/run/dbus/system_bus_socket` y sale con código 0.
