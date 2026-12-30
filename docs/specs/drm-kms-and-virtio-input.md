# Especificación: DRM/KMS básico (`/dev/dri/card0`) y `virtio-input` (`/dev/input/event*`)

Estado: Verificado contra headers x86_64 de Linux (`drm/drm.h`, `drm/drm_mode.h`, `linux/input.h`).

## Principio de arquitectura
El núcleo (`kernel/src/drivers/drm.rs` y `kernel/src/drivers/virtio_input.rs`) expone primitivas neutras (dumb buffers con frames físicos compartidos, presentación hacia `virtio_gpu`, cola de eventos de entrada e identificación de dispositivo). La codificación de constantes y structs Linux (`DRM_IOCTL_*`, `EVIOC*`) reside exclusivamente en `subsystems/linux/`.

## 1. DRM/KMS básico (`/dev/dri/card0`)
- `DRM_IOCTL_VERSION = 0xc0406400` (`sizeof = 64`)
- `DRM_IOCTL_GET_CAP = 0xc010640c` (`sizeof = 16`, `DRM_CAP_DUMB_BUFFER = 1`)
- `DRM_IOCTL_MODE_GETRESOURCES = 0xc04064a0` (`sizeof = 64`, 1 CRTC=1, 1 Encoder=2, 1 Connector=3)
- `DRM_IOCTL_MODE_GETCRTC = 0xc06864a1` / `SETCRTC = 0xc06864a2` (`sizeof = 104`)
- `DRM_IOCTL_MODE_GETENCODER = 0xc01464a6` (`sizeof = 20`)
- `DRM_IOCTL_MODE_GETCONNECTOR = 0xc05064a7` (`sizeof = 80`, `drm_mode_modeinfo` = 68 bytes)
- `DRM_IOCTL_MODE_ADDFB = 0xc01c64ae` (`sizeof = 28`)
- `DRM_IOCTL_MODE_ADDFB2 = 0xc06864b8` (`sizeof = 104`)
- `DRM_IOCTL_MODE_CREATE_DUMB = 0xc02064b2` (`sizeof = 32`)
- `DRM_IOCTL_MODE_MAP_DUMB = 0xc01064b3` (`sizeof = 16`, `offset = handle << 24`)
- `DRM_IOCTL_MODE_DESTROY_DUMB = 0xc00464b4` (`sizeof = 4`)
- `DRM_IOCTL_MODE_PAGE_FLIP = 0xc01864b0` (`sizeof = 24`)
- `mmap(MAP_SHARED)` sobre `/dev/dri/card0` con `offset = handle << 24` mapea los frames físicos del dumb buffer cero-copia.
- `SETCRTC` y `PAGE_FLIP` copian el dumb buffer al scanout de `virtio-gpu` y ejecutan `flush_all()`.

## 2. Driver PCI `virtio-input` (`device_id = 0x1052`)
- Dispositivos VirtIO 1.x modernos con capacidades PCI (`COMMON_CFG=1`, `NOTIFY_CFG=2`, `DEVICE_CFG=4`).
- Virtqueue 0 (`eventq`) con 16 buffers `#[repr(C)] struct VirtioInputEvent { event_type: u16, code: u16, value: u32 }`.
- Lectura de nombre vía `VIRTIO_INPUT_CFG_ID_NAME` (`select = 0x01`).
- Expuestos en `/dev/input/event1` (y `/dev/input/event2` si hay 2 dispositivos); `/dev/input/event0` sigue siendo el ratón PS/2.
- Ioctls evdev soportados en `/dev/input/event*`:
  - `EVIOCGVERSION = 0x80044501` (`0x00010001`)
  - `EVIOCGID = 0x80084502` (`struct input_id`, 8 bytes)
  - `EVIOCGNAME(len)` (`_IOC(_IOC_READ, 'E', 0x06, len)`)
  - `EVIOCGBIT(ev, len)` (`_IOC(_IOC_READ, 'E', 0x20 + ev, len)`)
  - `EVIOCGRAB = 0x40044590`
