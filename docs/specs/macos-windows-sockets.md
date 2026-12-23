# Especificación: Sockets datagrama en macOS (BSD) y Windows (Winsock) sobre la pila `roket`

## Referencias verificadas
### macOS / XNU (`/home/pep/Projects/refs/xnu`)
- `bsd/kern/syscalls.master`: `29 recvfrom`, `97 socket`, `104 bind`, `133 sendto` (clase UNIX: `RAX = 0x2000000 | nr`).
- `bsd/sys/socket.h`: `AF_INET = 2`, `SOCK_DGRAM = 2`. `bsd/netinet/in.h`: `IPPROTO_ICMP = 1`, `IPPROTO_UDP = 17`.
- `struct sockaddr_in` (16 bytes): `sin_len: u8 (=16)`, `sin_family: u8 (=2)`, `sin_port: be16`, `sin_addr: 4 bytes`, `sin_zero: 8 bytes`.
- Convención de error: `RFLAGS.CF = 1` y `errno` positivo en `RAX`.
- Argumentos: `RDI, RSI, RDX, R10, R8, R9`.

### Windows / Wine (`/home/pep/Projects/refs/wine`)
- `include/winsock.h`: `AF_INET = 2`, `SOCK_DGRAM = 2`, `INVALID_SOCKET = (SOCKET)(~0)`, `SOCKET_ERROR = -1`.
- `struct sockaddr_in` (16 bytes): `sin_family: u16 (=2, little-endian)`, `sin_port: be16`, `sin_addr: 4 bytes`, `sin_zero: 8 bytes`.
- `SOCKET` = `UINT_PTR`; en `roket` es el `HANDLE` unificado (`handle << 2`), por lo que `closesocket` reutiliza `NtClose`.

## Exports `ws2_32.dll` (stubs Ring 3 -> syscalls internos `win32k`-style)
| Export | SSN | Argumentos (ABI Win64 -> `R10, RDX, R8, R9, [RSP+0x28], [RSP+0x30]`) | Retorno |
|---|---:|---|---|
| `WSAStartup` | `0x1020` | `wVersion, lpWSAData` | `0` |
| `WSACleanup` | `0x1021` | — | `0` |
| `socket` | `0x1010` | `af, type, protocol` | `SOCKET` o `INVALID_SOCKET` |
| `bind` | `0x1011` | `s, name, namelen` | `0` o `-1` |
| `sendto` | `0x1012` | `s, buf, len, flags, to, tolen` | bytes o `-1` |
| `recvfrom` | `0x1013` | `s, buf, len, flags, from, fromlen*` | bytes o `-1` |
| `closesocket` | `0x000F` (`NtClose`) | `s` | `0` |

Protocolos: `0`/`17` -> UDP; `1` -> ICMP datagram (extensión de `roket`, ver nota).

## Nota de compatibilidad (abierto)
- macOS soporta `SOCK_DGRAM + IPPROTO_ICMP` de forma nativa (ping sin privilegios). En Windows real se requiere `SOCK_RAW`/`IcmpSendEcho`
  (`iphlpapi`); queda **abierto**: la primera iteración de Winsock solo prueba UDP.
- Sin TCP ni `select`/`WSAPoll` (abierto).

## Núcleo (`kernel/`)
Sin cambios de ABI: ambas personalidades usan `net::SocketObject` mediante `bind_port`/`send_to`/`recv_from`.
