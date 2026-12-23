# Especificación: `getsockname`, `getpeername` y `shutdown` en Linux (x86_64)

## 1. Referencias verificadas (`../refs/linux`)
- `arch/x86/entry/syscalls/syscall_64.tbl`:
  - `48 common shutdown sys_shutdown`
  - `51 common getsockname sys_getsockname`
  - `52 common getpeername sys_getpeername`
- `include/linux/net.h`: `enum { SHUT_RD, SHUT_WR, SHUT_RDWR }` → `0`, `1`, `2`.
- `include/uapi/linux/in.h`: `struct sockaddr_in` (16 bytes): `sin_family: u16 (=AF_INET=2)`, `sin_port: be16`, `sin_addr: [u8; 4]` (orden de red), `__pad: [u8; 8]`.
- `include/uapi/asm-generic/errno.h`: `EBADF = 9`, `EINVAL = 22`, `ENOTCONN = 107`.

## 2. Número de syscall y convención de llamada
x86_64 SysV (`RAX = nr`, argumentos `RDI, RSI, RDX, R10, R8, R9`; retorno `-errno`):
| Syscall | `RAX` | Argumentos |
|---|---:|---|
| `shutdown` | `48` | `int fd (RDI), int how (RSI)` |
| `getsockname` | `51` | `int fd (RDI), struct sockaddr_in *addr (RSI), socklen_t *addrlen (RDX)` |
| `getpeername` | `52` | `int fd (RDI), struct sockaddr_in *addr (RSI), socklen_t *addrlen (RDX)` |

Los handles de `roket` son `handle << 2` (`parse_fd` los convierte al handle neutro).

## 3. Estructuras ABI
`struct sockaddr_in` = 16 bytes: `+0 sin_family(u16 LE = 2)`, `+2 sin_port(u16 BE)`, `+4 sin_addr(4 bytes)`, `+8..16 padding = 0`.
`__kernel_sockaddr_storage` / `socklen_t` = `u32` LE. Se escribe `addrlen = 16` en `*addrlen` si el puntero no es nulo.

## 4. Semántica, flags y valores de retorno
- `getsockname`: devuelve la dirección local del socket.
  - UDP/TCP: `sin_addr = LOCAL_IP (10.0.2.15)` cuando hay puerto asignado (por `bind`, `connect` o `sendto`); si el socket aún no tiene puerto (`port == 0`), `sin_addr = 0.0.0.0`, `sin_port = 0`.
  - ICMP ping socket: `sin_port = identifier` asignado al abrir el socket (`0x5000 + id`), `sin_addr = LOCAL_IP`.
  - Retorna `0`, o `-EBADF` / `-EFAULT` / `-EINVAL` (`addr == NULL` o `*addrlen < 16`).
- `getpeername`: devuelve la dirección del par conectado.
  - TCP con handshake completado (`Established` / `PeerClosed`): `sin_addr = remote_ip`, `sin_port = remote_port`; retorna `0`.
  - TCP sin conectar: `-ENOTCONN`.
  - UDP/ICMP (sin conexión): `sin_addr = 0.0.0.0`, `sin_port = 0`, retorna `0` (coherente con `sendto` explícito).
  - Errores: `-EBADF`, `-EFAULT`, `-EINVAL`.
- `shutdown(fd, how)`:
  - `how ∈ {0 (SHUT_RD), 1 (SHUT_WR), 2 (SHUT_RDWR)}`; cualquier otro valor → `-EINVAL`.
  - TCP:
    - `SHUT_RD`: marca `read_closed`, descarta el stream RX pendiente; `read` sobre el socket retorna `0` (EOF) sin bloquear.
    - `SHUT_WR`: si la conexión está `Established` o `PeerClosed`, envía `FIN|ACK` con `snd_nxt`/`rcv_nxt`, marca `write_closed` (escrituras posteriores fallan con `-EPIPE`); `socket_close` no reenvía un segundo `FIN`.
    - `SHUT_RDWR`: aplica ambas.
    - Sobre socket TCP en `SynSent`/`Closed` se acepta la operación de cierre local sin enviar `FIN`.
  - UDP/ICMP: aceptado como cierre local sin paquete (Linux permite `shutdown` en datagramas); retorna `0`.
  - Errores: `-EBADF`, `-EINVAL`.

## 5. Seguridad y casos borde
- `addr == NULL` o `*addrlen < 16` → `-EINVAL` antes de tocar memoria de usuario.
- `copy_to_user` sobre `addr` y `addrlen` propagando `-EFAULT`.
- Sin `.unwrap()` / `.expect()` / `panic!` en las rutas del kernel; todo acceso a `SOCKETS` bajo `lock_irqsave()`.
- El `FIN` de `SHUT_WR` solo se envía si `arp_resolve` tiene éxito; un fallo de red no invalida el cierre local.

## 6. Mapeo a `kernel/`
Primitivas neutras nuevas en `kernel/src/net/mod.rs` (sin tipos ABI):
- `socket_local_addr(id) -> Result<([u8; 4], u16), KernelError>`
- `socket_peer_addr(id) -> Result<([u8; 4], u16), KernelError>` (`KernelError::NotConnected` si TCP no conectado)
- `socket_shutdown(id, how: u8) -> Result<(), KernelError>` (`0=RD, 1=WR, 2=RDWR`)
Métodos por defecto en `KernelObject`: `local_addr`, `peer_addr`, `shutdown`, implementados por `net::SocketObject`.
`KernelError::NotConnected` se traduce a `roket_linux::HostError::NotConnected` → `-ENOTCONN` (y a `IoError`/`NotSupported` en macOS/Windows, que no exponen aún estas syscalls).

## 7. Plan de prueba en QEMU
Binario `userland/tests/linux/net_opts.c` (ELF64 PIE estático, mismo estilo que `c_app.c`), ejecutado desde `roket-sh.elf` o vía `execve` en el boot test; marcador exacto:
`[TEST:linux-net-opts] PASS (getsockname+getpeername+shutdown+ENOTCONN+EINVAL)`
Casos cubiertos:
1. `socket(AF_INET, SOCK_DGRAM, 0)` → `getsockname` antes de `bind` = `0.0.0.0:0`; tras `bind` a puerto efímero → `10.0.2.15:<puerto>`.
2. `getpeername` en UDP sin conectar → `0.0.0.0:0`, retorno `0`.
3. `socket(AF_INET, SOCK_STREAM, 0)` → `getpeername` antes de `connect` → `-ENOTCONN`.
4. `connect` + `getsockname` (puerto local efímero `>= 45000`, IP `10.0.2.15`) + `getpeername` (`10.0.2.100:80`).
5. `shutdown(fd, SHUT_WR)` → `0`, `write` posterior → `-EPIPE`, `read` sigue recibiendo la respuesta HTTP; `shutdown(fd, 7)` → `-EINVAL`.
6. `shutdown` en UDP → `0`; `getsockname`/`getpeername` con `addrlen < 16` o `addr == NULL` → `-EINVAL`; fd inválido → `-EBADF`.
