# Especificación: IPC Local Neutro (`AF_UNIX`), `SCM_RIGHTS` y `memfd_create`

## 1. Objetivo
Implementar las primitivas neutras de comunicación local y memoria compartida cero-copia en el núcleo (`kernel/src/object/local_ipc.rs`, `kernel/src/object/memfd.rs`) que desbloquean simultáneamente:
1. Los **3 inits en userland** (`roket-systemd` ↔ `systemctl`, `services.exe` ↔ `sc.exe`, `launchd` ↔ `launchctl`).
2. El **servidor Wayland** (`wl_shm` + `xdg_shell` + `wl_seat` sobre `/tmp/wayland-0`).

## 2. ABI Linux `x86_64` verificada (GCC)
| Símbolo | Valor | Layout |
| :--- | :--- | :--- |
| `AF_UNIX` | `1` | `sockaddr_un`: `110` B (`sun_family@0`, `sun_path@2`) |
| `SOL_SOCKET` / `SCM_RIGHTS` | `1` / `1` | `cmsghdr`: `16` B (`cmsg_len@0`, `cmsg_level@8`, `cmsg_type@12`) |
| `SYS_sendmsg` / `SYS_recvmsg` | `46` / `47` | `msghdr`: `56` B (`msg_iov@16`, `msg_iovlen@24`, `msg_control@32`, `msg_controllen@40`) |
| `SYS_socketpair` | `53` | `(domain, type, proto, sv[2])` |
| `SYS_memfd_create` | `319` | `(name, flags)` (`MFD_CLOEXEC = 1`) |

## 3. Primitivas neutras en el núcleo
- **`LocalEndpointObject`**:
  - Estados: `Unbound`, `Listening { path, backlog, queue }`, `Connected { rx, tx }`.
  - Cada dirección (`StreamBuf`) contiene `bytes: VecDeque<u8>` (cap 8192), `handles: VecDeque<Arc<dyn KernelObject>>` (cap 16 para paso de capacidades/FDs) y `closed_write: bool`.
  - `Drop`: marca EOF en `tx` y desregistra listeners del registro global `UNIX_LISTENERS`.
- **`MemFdObject`**:
  - Almacena frames físicos de 4 KiB (`Vec<PhysAddr>`), creciendo/alojando frames en cero al escribir o hacer `ftruncate`.
  - Expone `mmap_shared_frames(page_off, page_count)` usando `PageFlags::SHARED_FRAME` para compartir exactamente las mismas páginas físicas entre procesos vía `SCM_RIGHTS` (base real de `wl_shm`).
