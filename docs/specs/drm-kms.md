# DRM/KMS Subsystem Specification (`docs/specs/drm-kms.md`)

Status: **Implemented / Verified** (Linux x86_64 UAPI verified against `/usr/include/drm/drm.h` and `/usr/include/drm/drm_mode.h`).

## 1. Architecture Separation (`kernel/` vs `subsystems/linux/`)

- `kernel/src/drivers/drm.rs` exposes an ABI-neutral display controller object (`DrmCardObject`) mounted at `/dev/dri/card0`.
- `kernel/` does **not** import Linux ioctl numbers, `drm_mode_*` structs, or `errno` values.
- `subsystems/linux/src/syscall.rs` (`sys_drm_ioctl`) translates Linux x86_64 DRM/KMS ioctls and binary ABI structs onto neutral `SyscallHost` methods backed by `kernel/src/drivers/drm.rs`.
- Both `virtio-gpu` and Limine UEFI GOP linear framebuffers are supported transparently via `virtio_gpu::dimensions()`, `write_pixels_at()`, `flush_lines()`, and `flush_all()`.

## 2. Display Resource Model

- **CRTC**: ID `1`
- **Encoder**: ID `2` (`possible_crtcs = 1`)
- **Connector**: ID `3` (`DRM_MODE_CONNECTOR_VIRTUAL = 15`, `DRM_MODE_CONNECTED = 1`)
- **Primary Plane**: ID `4` (`possible_crtcs = 1`, formats `XRGB8888 = 0x34325258`, `ARGB8888 = 0x34325241`)
- **Property Blobs**: IDs `100+` (`MAX_PROP_BLOBS = 32`, kernel limit `65536` bytes, Linux ioctl stack buffer `4096` bytes)
- **Dumb Buffers**: `MAX_DUMB_BUFFERS = 32`, 4 KiB physical frames mapped via fake offset `handle << 24` (`16 MiB` stride)
- **Master Ownership**: Tracked per open `DrmCardObject` via `card_id`. Opening `/dev/dri/card0` claims master automatically if unowned; closing (`Drop`) releases it.
- **Event Queue**: Per-`DrmCardObject` `VecDeque<[u8; 32]>` (`MAX_CARD_EVENTS = 64`), exposed through `KernelObject::poll_status()` and `KernelObject::read_with_mode()`.

## 3. Verified Linux x86_64 IOCTLs

| IOCTL | Value | Struct Size | Notes |
| --- | --- | --- | --- |
| `DRM_IOCTL_VERSION` | `0xc0406400` | 64 | `roket_drm` 1.0.0, date `20261230`, desc `roket KMS` |
| `DRM_IOCTL_GET_CAP` | `0xc010640c` | 16 | `DUMB_BUFFER=1`, `TIMESTAMP_MONOTONIC=1`, `CURSOR_WIDTH=64`, `CURSOR_HEIGHT=64`, `ADDFB2_MODIFIERS=0` |
| `DRM_IOCTL_SET_CLIENT_CAP` | `0x4010640d` | 16 | Accepts `UNIVERSAL_PLANES (2)` and `ATOMIC (3)`; unknown caps return `-EINVAL` |
| `DRM_IOCTL_SET_MASTER` | `0x0000641e` | 0 | Succeeds if unowned or owned by caller FD, else `-EACCES` |
| `DRM_IOCTL_DROP_MASTER` | `0x0000641f` | 0 | Releases master if owned by caller FD |
| `DRM_IOCTL_GEM_CLOSE` | `0x40086409` | 8 | Frees dumb buffer handle |
| `DRM_IOCTL_WAIT_VBLANK` | `0xc018643a` | 24 | Returns monotonic 60 Hz `sequence` and `(tval_sec, tval_usec)` |
| `DRM_IOCTL_MODE_GETRESOURCES` | `0xc04064a0` | 64 | Lists active FBs, CRTC `1`, Encoder `2`, Connector `3` |
| `DRM_IOCTL_MODE_GETCRTC` | `0xc06864a1` | 104 | Returns CRTC `1`, `active_fb`, full `drm_mode_modeinfo` |
| `DRM_IOCTL_MODE_SETCRTC` | `0xc06864a2` | 104 | Updates `crtc_active = (fb_id != 0)` and presents `fb_id` |
| `DRM_IOCTL_MODE_GETENCODER` | `0xc01464a6` | 20 | Encoder `2` -> CRTC `1` |
| `DRM_IOCTL_MODE_GETCONNECTOR` | `0xc05064a7` | 80 | Connector `3`, 1 mode (`<w>x<h>@60`), property `10` (`CRTC_ID`) |
| `DRM_IOCTL_MODE_GETPROPERTY` | `0xc04064aa` | 64 | Metadata for property IDs `10..=22` |
| `DRM_IOCTL_MODE_GETPROPBLOB` | `0xc01064ac` | 16 | Reads property blob bytes |
| `DRM_IOCTL_MODE_GETFB` | `0xc01c64ad` | 28 | Queries `FbInfo` |
| `DRM_IOCTL_MODE_ADDFB` | `0xc01c64ae` | 28 | Registers FB with `XRGB8888` |
| `DRM_IOCTL_MODE_RMFB` | `0xc00464af` | 4 | Removes FB entry without freeing dumb buffer |
| `DRM_IOCTL_MODE_PAGE_FLIP` | `0xc01864b0` | 24 | Presents `fb_id`; emits `DRM_EVENT_FLIP_COMPLETE` if flag `0x1` set |
| `DRM_IOCTL_MODE_DIRTYFB` | `0xc01864b1` | 24 | Flushes clipped row span (up to 64 `drm_clip_rect`s) or full FB |
| `DRM_IOCTL_MODE_CREATE_DUMB` | `0xc02064b2` | 32 | Allocates zeroed physical frames |
| `DRM_IOCTL_MODE_MAP_DUMB` | `0xc01064b3` | 16 | Returns `handle << 24` |
| `DRM_IOCTL_MODE_DESTROY_DUMB` | `0xc00464b4` | 4 | Releases dumb buffer and referencing FBs |
| `DRM_IOCTL_MODE_GETPLANERESOURCES` | `0xc01064b5` | 16 | 1 plane: ID `4` |
| `DRM_IOCTL_MODE_GETPLANE` | `0xc02064b6` | 32 | Plane `4`, CRTC `1`, `active_fb`, formats `XR24`/`AR24` |
| `DRM_IOCTL_MODE_SETPLANE` | `0xc03064b7` | 48 | Validates plane `4`, presents `fb_id` |
| `DRM_IOCTL_MODE_ADDFB2` | `0xc06864b8` | 104 | Registers FB with explicit `pixel_format` |
| `DRM_IOCTL_MODE_OBJ_GETPROPERTIES` | `0xc02064b9` | 32 | Properties for CRTC `1`, Connector `3`, Plane `4` |
| `DRM_IOCTL_MODE_OBJ_SETPROPERTY` | `0xc01864ba` | 24 | Sets `ACTIVE`, `MODE_ID`, `FB_ID`, `CRTC_ID` |
| `DRM_IOCTL_MODE_ATOMIC` | `0xc03864bc` | 56 | Validates objects/props (max 16 objs, 64 props), respects `TEST_ONLY (0x100)` and `PAGE_FLIP_EVENT (0x1)` |
| `DRM_IOCTL_MODE_CREATEPROPBLOB` | `0xc01064bd` | 16 | Stores opaque blob (`100+`) |
| `DRM_IOCTL_MODE_DESTROYPROPBLOB` | `0xc00464be` | 4 | Deletes blob |
| `DRM_IOCTL_MODE_GETFB2` | `0xc06864ce` | 104 | Queries `FbInfo` in `drm_mode_fb_cmd2` layout |

## 4. Property ID Table

| ID | Name | Object | Flags | Value |
| --- | --- | --- | --- | --- |
| `10` | `CRTC_ID` | Connector `3`, Plane `4` | `OBJECT \| ATOMIC` | `1` (or `0` when inactive) |
| `11` | `ACTIVE` | CRTC `1` | `RANGE \| ATOMIC` | `0..=1` (`crtc_active`) |
| `12` | `MODE_ID` | CRTC `1` | `BLOB \| ATOMIC` | `mode_blob_id` |
| `13` | `type` | Plane `4` | `ENUM \| IMMUTABLE` | `1` (`Primary`) |
| `14` | `FB_ID` | Plane `4` | `OBJECT \| ATOMIC` | `active_fb` |
| `15` | `SRC_X` | Plane `4` | `RANGE \| ATOMIC` | `0` |
| `16` | `SRC_Y` | Plane `4` | `RANGE \| ATOMIC` | `0` |
| `17` | `SRC_W` | Plane `4` | `RANGE \| ATOMIC` | `width << 16` |
| `18` | `SRC_H` | Plane `4` | `RANGE \| ATOMIC` | `height << 16` |
| `19` | `CRTC_X` | Plane `4` | `RANGE \| ATOMIC` | `0` |
| `20` | `CRTC_Y` | Plane `4` | `RANGE \| ATOMIC` | `0` |
| `21` | `CRTC_W` | Plane `4` | `RANGE \| ATOMIC` | `width` |
| `22` | `CRTC_H` | Plane `4` | `RANGE \| ATOMIC` | `height` |

## 5. `struct drm_event_vblank` (32 bytes)

| Offset | Field | Type | Value |
| --- | --- | --- | --- |
| `0` | `base.type` | `u32` | `DRM_EVENT_FLIP_COMPLETE = 2` (or `VBLANK = 1`) |
| `4` | `base.length` | `u32` | `32` |
| `8` | `user_data` | `u64` | Caller `user_data` |
| `16` | `tv_sec` | `u32` | Monotonic seconds |
| `20` | `tv_usec` | `u32` | Monotonic microseconds |
| `24` | `sequence` | `u32` | Monotonic vblank sequence |
| `28` | `crtc_id` | `u32` | `1` |
