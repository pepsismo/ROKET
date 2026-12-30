# Especificación: Almacenamiento Multi-Disco `VirtIO-blk`, `ext4` (R/W) y `btrfs` (Probe)

## 1. Objetivo
Generalizar el controlador `VirtIO-blk` a múltiples discos PCI (`MAX_BLK_DEVS = 4`), montar un segundo disco **`ext4`** de 16 MiB en **`/mnt/ext4`** con soporte real de lectura, creación/escritura, directorios y enlaces simbólicos rápidos (`S_ISLNK`), y añadir un parser/probe verificado del superbloque **`btrfs`** (`_BHRfS_M`).

## 2. Estructuras en disco verificadas

### 2.1 `ext4` (`kernel/src/fs/ext4.rs`)
- **Superbloque** en offset de byte `1024`:
  - `s_inodes_count @ 0 (u32)`, `s_blocks_count_lo @ 4 (u32)`, `s_log_block_size @ 24 (u32)` (`block_size = 1024 << s_log_block_size`)
  - `s_blocks_per_group @ 32 (u32)`, `s_inodes_per_group @ 40 (u32)`
  - `s_magic @ 56 (u16 = 0xEF53)`
  - `s_inode_size @ 88 (u16)`, `s_feature_incompat @ 96 (u32)` (`0x80` = 64-bit descriptors)
  - `s_volume_name @ 120 ([u8; 16])`, `s_desc_size @ 254 (u16)`
- **Descriptor de grupo** (`32` bytes sin flag 64-bit, `64` con flag):
  - `bg_block_bitmap_lo @ 0`, `bg_inode_bitmap_lo @ 4`, `bg_inode_table_lo @ 8`
  - `bg_free_blocks_count_lo @ 12`, `bg_free_inodes_count_lo @ 14`
- **Inodo** (`128` o `256` bytes):
  - `i_mode @ 0 (u16)`, `i_size_lo @ 4 (u32)`, `i_links_count @ 26 (u16)`, `i_blocks_lo @ 28 (u32)`, `i_flags @ 32 (u32)` (`EXT4_EXTENTS_FL = 0x80000`), `i_block @ 40 ([u8; 60])`
- **Árbol de extents** (`eh_magic = 0xF30A`):
  - Header (12 B): `eh_magic @ 0`, `eh_entries @ 2`, `eh_max @ 4`, `eh_depth @ 6`
  - Leaf (`eh_depth == 0`, 12 B): `ee_block @ 0`, `ee_len @ 4`, `ee_start_hi @ 6`, `ee_start_lo @ 8`
  - Index (`eh_depth > 0`, 12 B): `ei_block @ 0`, `ei_leaf_lo @ 4`, `ei_leaf_hi @ 8`
- **Entrada de directorio (`ext4_dir_entry_2`)**: `inode @ 0 (u32)`, `rec_len @ 4 (u16)`, `name_len @ 6 (u8)`, `file_type @ 7 (u8)`, `name @ 8`.
- Formateo reproducible de `build/roket-ext4.img`:
  `mkfs.ext4 -q -F -b 4096 -O extent,^metadata_csum,^64bit -L ROKET_EXT4` (sin `metadata_csum` para que las escrituras deterministas del núcleo pasen `e2fsck -fn` con exit `0`).

### 2.2 `btrfs` (`kernel/src/fs/btrfs.rs`)
- **Superbloque primario** en offset `0x10000` (65536):
  - `fsid @ 32 ([u8; 16])`, `magic @ 64 ([u8; 8] = b"_BHRfS_M")`
  - `generation @ 72 (u64)`, `root @ 80 (u64)`, `chunk_root @ 88 (u64)`, `total_bytes @ 112 (u64)`
  - `sectorsize @ 144 (u32)`, `nodesize @ 148 (u32)`, `label @ 299 ([u8; 256])`

## 3. Montaje híbrido
- Disco `0` (`build/roket-uefi.img`, FAT32): `/` y `/c` (`C:\`).
- Disco `1` (`build/roket-ext4.img`, `ext4` 16 MiB): `/mnt/ext4`.
- Verificación: `[TEST:vfs-ext4] PASS (read+symlink+write)`, `[TEST:btrfs-probe] PASS (magic=_BHRfS_M)`, `fsck.fat -n build/roket-uefi.img`, y `e2fsck -fn build/roket-ext4.img`.
