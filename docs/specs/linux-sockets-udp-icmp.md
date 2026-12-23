# Especificación: Sockets datagrama Linux (`UDP` + `ICMP` ping socket) sobre `VirtIO-net`

## Referencias verificadas
- `/home/pep/Projects/refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `41 socket`, `44 sendto`, `45 recvfrom`, `49 bind`
- `/home/pep/Projects/refs/linux/include/linux/socket.h`: `AF_INET = 2`
- `/home/pep/Projects/refs/linux/include/linux/net.h`: `SOCK_DGRAM = 2`
- `/home/pep/Projects/refs/linux/include/uapi/linux/in.h`: `IPPROTO_ICMP = 1`, `IPPROTO_UDP = 17`,
  `struct sockaddr_in` (16 bytes): `sin_family: u16 (=2)`, `sin_port: be16`, `sin_addr: 4 bytes (orden de red)`, `pad: 8 bytes`.

## Firmas (x86_64 SysV, retorno `-errno`)
- `socket(domain=AF_INET, type=SOCK_DGRAM (| flags 0x80800 ignorados), protocol ∈ {0, 17 -> UDP; 1 -> ICMP "ping socket"})`
- `bind(fd, const struct sockaddr_in *addr, socklen_t len)` (solo UDP; puerto 0 = efímero)
- `sendto(fd, buf, len, flags, const struct sockaddr_in *dest, socklen_t addrlen)`
  - UDP: payload máximo 1472 bytes; puerto origen efímero si no hubo `bind`.
  - ICMP: `buf` es un mensaje ICMP echo request; el núcleo fija `identifier` (propio del socket) y recalcula el checksum (semántica de ping socket de Linux).
- `recvfrom(fd, buf, len, flags, struct sockaddr_in *src, socklen_t *addrlen)`
  - Bloquea hasta timeout interno; sin datos -> `-EAGAIN`.
  - ICMP: devuelve el mensaje ICMP (sin cabecera IP) del echo reply asociado al identifier del socket.

## Primitivas neutras en `kernel/`
`net::socket_open(kind)`, `socket_bind`, `socket_send_to`, `socket_recv_from`, `socket_close`; objeto `net::SocketObject`
(`KernelObject` con `bind_port`/`send_to`/`recv_from`). Ningún tipo Linux entra en `kernel/`; la traducción `sockaddr_in`
vive en `subsystems/linux/`.

## Pila IPv4 (RX dispatcher `net::poll()`)
- ARP request a `10.0.2.15` -> ARP reply.
- ICMP echo request a `10.0.2.15` -> echo reply; ICMP echo reply -> cola del socket ICMP con ese identifier.
- UDP -> cola del socket UDP enlazado al puerto destino (máx. 32 datagramas).
- Abiertos: fragmentación IP, TTL exceeded, TCP.
