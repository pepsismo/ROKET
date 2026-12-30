# Especificación: Servidor Wayland (`wl_shm`) y panel estilo XFCE

Estado: Verificado para implementación en `roket` v0.1.0.

## Arquitectura
- Binarios en espacio de usuario Linux (`-nostdlib -fPIE -pie`):
  - `/bin/roket-wayland.elf`: compositor Wayland mínimo sobre `AF_UNIX` `/tmp/wayland-0` y `/dev/fb0` (`mmap(MAP_SHARED)` + `msync`).
  - `/bin/wl_client.elf`: cliente Wayland mínimo que asigna un buffer `180×96` con `memfd_create` y lo envía por `SCM_RIGHTS`.
- El núcleo (`kernel/`) no conoce Wayland ni XFCE; todo corre sobre primitivas neutras (`AF_UNIX`, `SCM_RIGHTS`, `memfd_create`, `mmap(MAP_SHARED)`, `/dev/fb0`).

## Formato de trama (Wayland wire protocol, little-endian)
Cabecera estándar de 8 bytes:
- `u32 object_id` (offset `0`)
- `u32 size_opcode` (offset `4`): `(total_bytes << 16) | opcode`

Strings codificadas como `u32 len` (incluyendo `\0`) + bytes + padding a múltiplo de 4 bytes.

## Interfaces y opcodes implementados
| Objeto | Dirección | Opcode | Firma |
| --- | --- | --- | --- |
| `wl_display` (`1`) | req | `0` | `sync(new_id cb)` |
| `wl_display` (`1`) | req | `1` | `get_registry(new_id reg)` |
| `wl_callback` | evt | `0` | `done(u32 serial)` |
| `wl_registry` | evt | `0` | `global(u32 name, str iface, u32 ver)` |
| `wl_registry` | req | `0` | `bind(u32 name, str iface, u32 ver, u32 new_id)` |
| `wl_compositor` | req | `0` | `create_surface(new_id surf)` |
| `wl_shm` | req | `0` | `create_pool(new_id pool, fd via SCM_RIGHTS, i32 size)` |
| `wl_shm_pool` | req | `0` | `create_buffer(new_id buf, i32 off, i32 w, i32 h, i32 stride, u32 fmt)` |
| `wl_surface` | req | `1` | `attach(u32 buf, i32 x, i32 y)` |
| `wl_surface` | req | `6` | `commit()` |

## Composición XFCE mínima sobre `/dev/fb0`
1. Panel superior de 24 px (`#232A34`) con línea de acento (`#38BDF8`), botón izquierdo estilo *Applications* y píldora derecha de estado.
2. Marco de ventana (`#2E3A4A`) para la superficie `wl_surface` y copia directa de píxeles desde el `memfd` compartido (`MAP_SHARED`) hacia `/dev/fb0`.
3. `msync(fb, map_len, MS_SYNC)` para presentar el cuadro en VirtIO-GPU.

## Verificación (`roket-wayland --demo`)
En modo `--demo`, el servidor enlaza `/tmp/wayland-0`, ejecuta `/bin/wl_client.elf`, procesa `get_registry` → `bind` → `create_surface` → `create_pool` (`SCM_RIGHTS`) → `create_buffer` → `attach` → `commit` → `sync`, envía `wl_callback::done`, espera `exit(0)` del cliente e imprime:
```text
[TEST:wayland-shm] PASS (wl_display+wl_registry+wl_shm+scm_rights+wl_surface-commit+xfce-panel)
```
