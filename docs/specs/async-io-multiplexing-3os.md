# Especificación: Multiplexación Asíncrona de E/S en 3 Sistemas Operativos (`epoll`, `eventfd`, `kqueue`, `select`)

## 1. Objetivo
Construir primitivas neutras de multiplexación y notificación de eventos en `kernel/src/object/` (`EventCounterObject` e `IoMuxObject`) y proyectar sobre ellas las APIs nativas de multiplexación asíncrona de **Linux (`epoll`, `eventfd`, `select`)**, **macOS (`kqueue`/`kevent`, `select`, `poll`)** y **Windows (`ws2_32!select`)** sin duplicar estado en el núcleo.

## 2. Layouts y constantes ABI verificados
1. **Linux `x86_64`** (verificado con GCC `<sys/epoll.h>`, `<sys/eventfd.h>`, `<sys/select.h>`):
   - Syscalls: `select (23)`, `pselect6 (270)`, `epoll_create (213)`, `epoll_create1 (291)`, `epoll_ctl (233)`, `epoll_wait (232)`, `epoll_pwait (281)`, `eventfd (284)`, `eventfd2 (290)`.
   - `struct epoll_event`: **`12` bytes** (`__EPOLL_PACKED`: `events: u32` en offset `0`, `data: u64` en offset `4`; leer/escribir como `[u8; 12]` sin referencias desalineadas).
   - Eventos/flags: `EPOLLIN = 0x1`, `EPOLLOUT = 0x4`, `EPOLLONESHOT = 0x4000_0000`, `EPOLLET = 0x8000_0000`, `EPOLL_CLOEXEC = 0x80000`, `EPOLL_CTL_ADD = 1`, `EPOLL_CTL_DEL = 2`, `EPOLL_CTL_MOD = 3`.
   - `eventfd2`: `EFD_SEMAPHORE = 0x1`, `EFD_NONBLOCK = 0x800`, `EFD_CLOEXEC = 0x80000`; lecturas/escrituras de `8` bytes (`u64` LE).
   - `struct timeval`: `16` bytes (`tv_sec: i64`, `tv_usec: i64`); `fd_set`: bitmap de hasta `1024` bits (`128` bytes).
2. **macOS / Darwin `x86_64`** (verificado contra `../refs/xnu/bsd/sys/event.h` y `bsd/kern/syscalls.master`):
   - Syscalls BSD (`class 2`): `select (93)`, `poll (230)`, `kqueue (362)`, `kevent (363)`.
   - `struct kevent` (`#pragma pack(4)`): **`32` bytes**:
     - `ident: u64` (offset `0`), `filter: i16` (`8`), `flags: u16` (`10`), `fflags: u32` (`12`), `data: i64` (`16`), `udata: u64` (`24`).
   - Filtros y flags: `EVFILT_READ = -1`, `EVFILT_WRITE = -2`, `EVFILT_USER = -10` (`NOTE_TRIGGER = 0x0100_0000`); `EV_ADD = 0x0001`, `EV_DELETE = 0x0002`, `EV_ENABLE = 0x0004`, `EV_DISABLE = 0x0008`, `EV_ONESHOT = 0x0010`, `EV_CLEAR = 0x0020`, `EV_RECEIPT = 0x0040`, `EV_DISPATCH = 0x0080`, `EV_ERROR = 0x4000`.
3. **Windows `x86_64` (`ws2_32.dll`)** (verificado con `x86_64-w64-mingw32-gcc` `<winsock2.h>`):
   - `ws2_32!select` (ordinal `@18`, `SSN = 0x101A`, stub offset `0x4C0`).
   - `fd_set` (Win64): `fd_count: u32` en offset `0`, `4` bytes de padding, `fd_array: [u64; 64]` en offset `8`.
   - `TIMEVAL` (LLP64): **`8` bytes** (`tv_sec: i32`, `tv_usec: i32`).

## 3. Primitivas neutras en `kernel/src/object/mod.rs`
- `EventCounterObject` (`ObjectKind::EventCounter`): contador atómico de 64 bits con modo normal o semáforo (`decrement = 1`), integración con `poll_status()` (`readable = count > 0`, `writable = count < u64::MAX - 1`) y soporte `NONBLOCK`.
- `IoMuxObject` (`ObjectKind::IoMux`): tabla de suscripciones `(key, filter_tag)` respaldada por `Arc<dyn KernelObject>` (o eventos de usuario sin objeto) con soporte para disparo por nivel, disparo por flanco (`edge_triggered`), `oneshot` (deshabilitación para `EPOLLONESHOT` o eliminación para `EV_ONESHOT`) y `dispatch_disable` (`EV_DISPATCH`).
