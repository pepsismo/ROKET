pub mod fat32;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::error::KernelError;
use crate::object::{KernelObject, ObjectKind, ObjectMeta, SeekFrom};
use crate::sync::spinlock::SpinLock;

/// Shared writable overlay store for files created or modified at runtime.
/// Paths in this overlay take precedence over read-only FAT32 disk files,
/// allowing Linux and Windows processes to create, write, and share files
/// seamlessly through the unified VFS.
static OVERLAY_FILES: SpinLock<Vec<(String, Arc<SpinLock<Vec<u8>>>)>> = SpinLock::new(Vec::new());

fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return String::from("/");
    }
    let mut out = String::new();
    for p in parts {
        out.push('/');
        out.push_str(p);
    }
    out
}

/// Resolves `path` (absolute or relative) against `cwd`, collapsing `.` and `..`.
pub fn resolve_path(cwd: &str, path: &str) -> String {
    if path.starts_with('/') {
        normalize_path(path)
    } else {
        let mut combined = String::from(cwd);
        if !combined.ends_with('/') {
            combined.push('/');
        }
        combined.push_str(path);
        normalize_path(&combined)
    }
}

/// Returns `true` if `path` refers to an existing directory on the FAT32 volume.
pub fn is_dir(path: &str) -> bool {
    let norm = normalize_path(path);
    fat32::list_dir(&norm).is_ok()
}

fn should_persist_to_fat32(norm: &str) -> bool {
    !norm.starts_with("/tmp/") && norm != "/tmp" && fat32::parent_dir_exists(norm)
}

/// Opens a file through the unified VFS (persistent FAT32 disk + `/tmp` RAM overlay).
pub fn open_file(
    path: &str,
    create: bool,
    truncate: bool,
    writable: bool,
) -> Result<Arc<FileObject>, KernelError> {
    let norm = normalize_path(path);

    // 1. Persistent FAT32 path (anything outside `/tmp` whose parent directory exists on disk).
    if should_persist_to_fat32(&norm) {
        return match fat32::read_file(&norm) {
            Ok(disk_bytes) => {
                if writable {
                    let initial = if truncate { Vec::new() } else { disk_bytes };
                    if truncate {
                        fat32::write_file(&norm, &initial)?;
                    }
                    Ok(Arc::new(FileObject::new_persistent(norm, initial)))
                } else {
                    Ok(Arc::new(FileObject::new(disk_bytes)))
                }
            }
            Err(KernelError::NotFound) if create && writable => {
                fat32::write_file(&norm, &[])?;
                Ok(Arc::new(FileObject::new_persistent(norm, Vec::new())))
            }
            Err(err) => Err(err),
        };
    }

    // 2. Check writable RAM overlay (e.g. `/tmp/shared.txt`).
    {
        let overlay = OVERLAY_FILES.lock_irqsave();
        if let Some((_, backing)) = overlay
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case(&norm))
        {
            if truncate && writable {
                backing.lock_irqsave().clear();
            }
            return Ok(Arc::new(FileObject::from_shared(
                Arc::clone(backing),
                writable,
            )));
        }
    }

    // 3. Fallback to FAT32 disk or create new overlay file if `create`.
    match fat32::read_file(&norm) {
        Ok(disk_bytes) => {
            if writable {
                let initial = if truncate { Vec::new() } else { disk_bytes };
                let backing = Arc::new(SpinLock::new(initial));
                OVERLAY_FILES
                    .lock_irqsave()
                    .push((norm, Arc::clone(&backing)));
                Ok(Arc::new(FileObject::from_shared(backing, true)))
            } else {
                Ok(Arc::new(FileObject::new(disk_bytes)))
            }
        }
        Err(KernelError::NotFound) if create && writable => {
            let backing = Arc::new(SpinLock::new(Vec::new()));
            OVERLAY_FILES
                .lock_irqsave()
                .push((norm, Arc::clone(&backing)));
            Ok(Arc::new(FileObject::from_shared(backing, true)))
        }
        Err(err) => Err(err),
    }
}

/// Creates a new persistent directory on the mounted FAT32 volume.
pub fn create_dir(path: &str) -> Result<(), KernelError> {
    let norm = normalize_path(path);
    fat32::create_dir(&norm)
}

/// Removes a file or empty directory from the RAM overlay or mounted FAT32 volume.
pub fn remove(path: &str) -> Result<(), KernelError> {
    let norm = normalize_path(path);
    {
        let mut overlay = OVERLAY_FILES.lock_irqsave();
        if let Some(idx) = overlay
            .iter()
            .position(|(p, _)| p.eq_ignore_ascii_case(&norm))
        {
            overlay.remove(idx);
            return Ok(());
        }
    }
    fat32::remove_entry(&norm)
}

/// Opens a directory for listing through the unified VFS.
pub fn open_dir(path: &str) -> Result<Arc<DirObject>, KernelError> {
    let norm = normalize_path(path);
    let entries = fat32::list_dir(&norm)?;
    Ok(Arc::new(DirObject {
        entries,
        cursor: SpinLock::new(0),
    }))
}

/// Neutral VFS directory object for `getdents64` / directory enumeration.
pub struct DirObject {
    entries: Vec<(String, bool)>,
    cursor: SpinLock<usize>,
}

impl KernelObject for DirObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Directory
    }

    fn next_dir_entry(&self) -> Result<Option<(String, bool)>, KernelError> {
        let mut idx = self.cursor.lock_irqsave();
        if *idx >= self.entries.len() {
            return Ok(None);
        }
        let entry = self.entries[*idx].clone();
        *idx += 1;
        Ok(Some(entry))
    }
}

/// Neutral VFS file object supporting read, write (when opened writable), seek, and metadata.
pub struct FileObject {
    data: Arc<SpinLock<Vec<u8>>>,
    cursor: SpinLock<usize>,
    writable: bool,
    persist_path: Option<String>,
}

impl FileObject {
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            data: Arc::new(SpinLock::new(data)),
            cursor: SpinLock::new(0),
            writable: false,
            persist_path: None,
        }
    }

    pub fn new_persistent(path: String, data: Vec<u8>) -> Self {
        Self {
            data: Arc::new(SpinLock::new(data)),
            cursor: SpinLock::new(0),
            writable: true,
            persist_path: Some(path),
        }
    }

    pub fn from_shared(data: Arc<SpinLock<Vec<u8>>>, writable: bool) -> Self {
        Self {
            data,
            cursor: SpinLock::new(0),
            writable,
            persist_path: None,
        }
    }
}

impl KernelObject for FileObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut pos = self.cursor.lock_irqsave();
        let data = self.data.lock_irqsave();
        if *pos >= data.len() {
            return Ok(0);
        }
        let avail = data.len() - *pos;
        let n = buf.len().min(avail);
        buf[..n].copy_from_slice(&data[*pos..*pos + n]);
        *pos += n;
        Ok(n)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        if !self.writable {
            return Err(KernelError::PermissionDenied);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let mut pos = self.cursor.lock_irqsave();
        let mut data = self.data.lock_irqsave();
        let end = pos.checked_add(buf.len()).ok_or(KernelError::OutOfMemory)?;
        if end > data.len() {
            data.resize(end, 0);
        }
        data[*pos..end].copy_from_slice(buf);
        *pos = end;
        if let Some(ref path) = self.persist_path {
            fat32::write_file(path, &data)?;
        }
        Ok(buf.len())
    }

    fn seek(&self, pos: SeekFrom) -> Result<u64, KernelError> {
        let mut cur = self.cursor.lock_irqsave();
        let len = self.data.lock_irqsave().len();
        let next: i64 = match pos {
            SeekFrom::Start(off) => i64::try_from(off).map_err(|_| KernelError::InvalidArgument)?,
            SeekFrom::Current(delta) => (*cur as i64)
                .checked_add(delta)
                .ok_or(KernelError::InvalidArgument)?,
            SeekFrom::End(delta) => (len as i64)
                .checked_add(delta)
                .ok_or(KernelError::InvalidArgument)?,
        };
        if next < 0 {
            return Err(KernelError::InvalidArgument);
        }
        *cur = next as usize;
        Ok(next as u64)
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::File,
            size: self.data.lock_irqsave().len() as u64,
        }
    }
}

/// Neutral display framebuffer object exposed at `/dev/fb0`.
pub struct FramebufferObject {
    cursor: SpinLock<usize>,
}

impl FramebufferObject {
    pub fn new() -> Self {
        Self {
            cursor: SpinLock::new(0),
        }
    }
}

impl KernelObject for FramebufferObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        let mut pos = self.cursor.lock_irqsave();
        let n = crate::drivers::virtio_gpu::write_pixels_at(*pos, buf)?;
        *pos = pos.saturating_add(n);
        Ok(n)
    }

    fn seek(&self, pos: SeekFrom) -> Result<u64, KernelError> {
        let mut cur = self.cursor.lock_irqsave();
        let len = crate::drivers::virtio_gpu::size_bytes();
        let next: i64 = match pos {
            SeekFrom::Start(off) => i64::try_from(off).map_err(|_| KernelError::InvalidArgument)?,
            SeekFrom::Current(delta) => (*cur as i64)
                .checked_add(delta)
                .ok_or(KernelError::InvalidArgument)?,
            SeekFrom::End(delta) => (len as i64)
                .checked_add(delta)
                .ok_or(KernelError::InvalidArgument)?,
        };
        if next < 0 {
            return Err(KernelError::InvalidArgument);
        }
        *cur = next as usize;
        Ok(next as u64)
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::File,
            size: crate::drivers::virtio_gpu::size_bytes() as u64,
        }
    }
}
