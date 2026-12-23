# Especificación: TCP (`SOCK_STREAM`) en la Pila Neutra y las 3 Personalidades

## Referencias verificadas
- `/home/pep/Projects/refs/linux`:
  - `arch/x86/entry/syscalls/syscall_64.tbl`: `41 socket`, `42 connect`, `44 sendto`, `45 recvfrom`, `48 shutdown`
  - `include/linux/net.h`: `SOCK_STREAM = 1`
  - `include/uapi/linux/in.h`: `IPPROTO_TCP = 6`
- `/home/pep/Projects/refs/wine`:
  - `include/winsock2.h`: `SOCK_STREAM = 1`, `IPPROTO_TCP = 6`, `connect`, `send`, `recv`, `closesocket`
- `/home/pep/Projects/refs/xnu`:
  - `bsd/kern/syscalls.master`: `97 socket` (`0x2000061`), `98 connect` (`0x2000062`), `3 read`, `4 write`
  - `bsd/sys/socket.h`: `SOCK_STREAM = 1`, `IPPROTO_TCP = 6`

## Máquina de estados TCP cliente en `kernel/src/net/mod.rs`
- Protocolo IPv4 `6` (`IP_PROTO_TCP`), checksum RFC 793 con pseudo-cabecera IPv4 de 12 bytes.
- Estados: `Closed -> SynSent -> Established -> PeerClosed / Reset`.
- `socket_connect(id, ip, port)`: handshake 3-way (`SYN` -> espera `SYN|ACK` -> envía `ACK`).
- `socket_write` / `send_to`: segmenta en bloques `<= 1200` bytes con `PSH|ACK` y confirma `ACK` (`snd_una == snd_nxt`).
- `socket_read` / `recv_from`: lee del stream `rx_stream`, enviando `ACK` por datos y `FIN` entrantes; en `PeerClosed` con buffer vacío retorna `0` (EOF).
- `Drop` / `socket_close`: envía `FIN|ACK` si la conexión estaba establecida.
