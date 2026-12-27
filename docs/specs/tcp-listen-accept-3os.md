# Especificación: Sockets TCP Pasivos (`listen` / `accept`) y Loopback IPv4 en Linux, Windows y macOS

## 1. Fuentes de referencia verificadas
- **Linux (`../refs/linux`)**:
  - `arch/x86/entry/syscalls/syscall_64.tbl`:
    - `43`: `sys_accept(int fd, struct sockaddr *upeer_sockaddr, int *upeer_addrlen)`
    - `50`: `sys_listen(int fd, int backlog)`
    - `288`: `sys_accept4(int fd, struct sockaddr *upeer_sockaddr, int *upeer_addrlen, int flags)` (`SOCK_NONBLOCK = 0x800`, `SOCK_CLOEXEC = 0x80000`).
- **macOS / XNU (`../refs/xnu`)**:
  - `bsd/kern/syscalls.master`:
    - `30`: `int accept(int s, caddr_t name, socklen_t *anamelen)`
    - `106`: `int listen(int s, int backlog)`
  - `struct sockaddr_in` Darwin (`16` bytes): `sin_len = 16` (`u8` offset 0), `sin_family = 2` (`AF_INET`, `u8` offset 1), `sin_port` (`u16` BE offset 2), `sin_addr` (`[u8; 4]` offset 4), `sin_zero` (`[u8; 8]` offset 8).
- **Windows / Wine (`../refs/wine`)**:
  - `dlls/ws2_32/ws2_32.spec`:
    - Ordinal `1`: `SOCKET WSAAPI accept(SOCKET s, struct sockaddr *addr, int *addrlen)` (`INVALID_SOCKET = !0u64`).
    - Ordinal `13`: `int WSAAPI listen(SOCKET s, int backlog)` (`0` éxito, `SOCKET_ERROR = -1` fallo).

---

## 2. Máquina de estados TCP pasiva y Loopback IPv4 (`kernel/src/net/mod.rs`)

### 2.1 Loopback local (`127.0.0.0/8` y `LOCAL_IP = 10.0.2.15`)
- `is_local_ip(ip)`: retorna `true` si `ip[0] == 127 || ip == LOCAL_IP`.
- Los paquetes IPv4 cuyo destino cumple `is_local_ip(dst_ip)` no requieren ARP en `virtio-net`: se encolan completos (cabecera IPv4 + segmento TCP/UDP/ICMP con checksum válido) en `LOOPBACK_QUEUE` (capacidad `64` paquetes) usando `src_ip = [127, 0, 0, 1]` para `127.0.0.0/8` o `LOCAL_IP` para `10.0.2.15`.
- `net::poll()` drena primero `LOOPBACK_QUEUE` hacia `handle_ipv4` y después la cola RX de `virtio-net`, haciendo que el handshake TCP de 3 vías (`SYN` -> `SYN|ACK` -> `ACK`), transferencia con control de secuencia y cierre `FIN|ACK` recorran exactamente la misma máquina de estados tanto en local como en red externa.
- Los bucles bloqueantes de `socket_connect`, `socket_accept`, `socket_stream_read` y `socket_stream_write` ceden CPU periódicamente (`task::yield_now()`) para que hilos o procesos cliente/servidor concurrentes progresen sin esperar al quantum de preempción LAPIC.

### 2.2 Estados `TcpState::Listen` y `TcpState::SynReceived`
- `socket_listen(id, backlog)`:
  - Requiere `SocketKind::Tcp` en estado `Closed` (o ya en `Listen`, actualizando `listen_backlog = backlog.clamp(1, 16)`).
  - Si `port == 0`, asigna puerto efímero libre automáticamente.
- Recepción de `SYN` en `handle_tcp`:
  1. Primero busca coincidencia exacta por 4-tupla `(dst_port, src_ip, src_port)` en sockets no `Listen`.
     - Si el hijo está en `SynReceived` y llega `ACK` con `seg_ack == snd_nxt`, transiciona a `Established` y procesa cualquier payload/`FIN` adjunto.
  2. Si no existe 4-tupla, busca un listener `TcpState::Listen` con `s.port == dst_port`:
     - Si `(flags & (TCP_SYN | TCP_ACK | TCP_RST)) == TCP_SYN` y `accept_queue.len() < listen_backlog`, instancia un socket hijo en `SynReceived` (`accepted = false`), lo registra en `listener.accept_queue` y responde `TCP_SYN | TCP_ACK`.
- `socket_accept(listener_id, nonblock)`:
  - Verifica que el socket esté en `TcpState::Listen` (`KernelError::InvalidArgument` si no).
  - Extrae el primer hijo en `accept_queue` cuyo estado sea `Established` o `PeerClosed`, lo marca `accepted = true` y retorna `(SocketObject, remote_ip, remote_port)`.
  - Si `nonblock == true` y no hay conexión lista tras `poll()`, retorna `KernelError::WouldBlock`.
- Al cerrar un listener (`socket_close`), cualquier hijo aún no aceptado (`accepted == false`) en su `accept_queue` se limpia y cierra automáticamente.

---

## 3. Traducción en personalidades (`subsystems/`)
- **Primitivas neutras en `KernelObject`**:
  - `listen_stream(&self, backlog: usize) -> Result<(), KernelError>`
  - `accept_stream(&self, nonblock: bool) -> Result<(Arc<dyn KernelObject>, [u8; 4], u16), KernelError>`
- **Linux (`subsystems/linux/`)**:
  - `SYS_LISTEN (50)`, `SYS_ACCEPT (43)`, `SYS_ACCEPT4 (288)` (`SOCK_NONBLOCK | SOCK_CLOEXEC`).
- **macOS (`subsystems/macos/`)**:
  - `BSD_LISTEN (106)`, `BSD_ACCEPT (30)` escribiendo `sockaddr_in` Darwin (`sin_len = 16, sin_family = 2`).
- **Windows (`subsystems/windows/`)**:
  - `ws2_32!listen` (ordinal `13`, `SSN 0x1018`, stub `0x4A0`) y `ws2_32!accept` (ordinal `1`, `SSN 0x1019`, stub `0x4B0`).
