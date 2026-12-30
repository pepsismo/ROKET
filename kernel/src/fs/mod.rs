pub mod btrfs;
pub mod ext4;
pub mod fat32;

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write as _;
use core::sync::atomic::Ordering;

use crate::error::KernelError;
use crate::object::{KernelObject, ObjectKind, ObjectMeta, SeekFrom};
use crate::sync::spinlock::SpinLock;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MountBackend {
    DevFs,
    ProcFs,
    TmpFs,
    Ext4,
    Fat32Subtree,
    Fat32Root,
}

struct MountPoint {
    prefix: &'static str,
    backend: MountBackend,
}

/// Neutral VFS mount table ordered by longest prefix first.
const MOUNTS: [MountPoint; 6] = [
    MountPoint {
        prefix: "/mnt/ext4",
        backend: MountBackend::Ext4,
    },
    MountPoint {
        prefix: "/dev",
        backend: MountBackend::DevFs,
    },
    MountPoint {
        prefix: "/proc",
        backend: MountBackend::ProcFs,
    },
    MountPoint {
        prefix: "/tmp",
        backend: MountBackend::TmpFs,
    },
    MountPoint {
        prefix: "/c",
        backend: MountBackend::Fat32Subtree,
    },
    MountPoint {
        prefix: "/",
        backend: MountBackend::Fat32Root,
    },
];

struct TmpFsState {
    dirs: Vec<String>,
    files: Vec<(String, Arc<SpinLock<Vec<u8>>>)>,
}

impl TmpFsState {
    const fn new() -> Self {
        Self {
            dirs: Vec::new(),
            files: Vec::new(),
        }
    }

    fn is_dir(&self, rel: &str) -> bool {
        rel.is_empty() || self.dirs.iter().any(|d| d == rel)
    }

    fn parent_is_dir(&self, rel: &str) -> bool {
        match rel.rfind('/') {
            Some(idx) => self.is_dir(&rel[..idx]),
            None => true,
        }
    }
}

static TMPFS: SpinLock<TmpFsState> = SpinLock::new(TmpFsState::new());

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

fn resolve_mount(norm: &str) -> (MountBackend, &str) {
    for m in &MOUNTS {
        if m.prefix == "/" {
            let rel = norm.strip_prefix('/').unwrap_or(norm);
            return (m.backend, rel);
        }
        if norm == m.prefix {
            return (m.backend, "");
        }
        if let Some(rest) = norm.strip_prefix(m.prefix)
            && let Some(rel) = rest.strip_prefix('/')
        {
            return (m.backend, rel);
        }
    }
    (MountBackend::Fat32Root, norm.strip_prefix('/').unwrap_or(norm))
}

fn is_mount_root(norm: &str) -> bool {
    MOUNTS.iter().any(|m| m.prefix == norm)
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

fn resolve_proc_target(seg: &str) -> Option<Arc<crate::task::Process>> {
    if seg == "self" {
        return crate::task::current_process();
    }
    let pid_num: u64 = seg.parse().ok()?;
    crate::task::find_process(crate::task::ProcessId(pid_num))
}

fn is_procfs_dir(rel: &str) -> bool {
    if rel.is_empty() {
        return true;
    }
    if !rel.contains('/') {
        return resolve_proc_target(rel).is_some();
    }
    false
}

fn generate_procfs_bytes(rel: &str) -> Result<Vec<u8>, KernelError> {
    match rel {
        "" => return Err(KernelError::InvalidArgument),
        "meminfo" => {
            let st = crate::mm::frame::stats();
            let (total_kb, free_kb) = (st.total_usable_frames * 4, st.free_frames * 4);
            let s = format!(
                "MemTotal:       {:8} kB\nMemFree:        {:8} kB\nMemAvailable:   {:8} kB\n",
                total_kb, free_kb, free_kb
            );
            return Ok(s.into_bytes());
        }
        "cpuinfo" => {
            let count = crate::arch::x86_64::smp::online_cpus();
            let mut s = String::new();
            for cpu in 0..count {
                s.push_str(&format!(
                    "processor\t: {}\n\
                     vendor_id\t: RoketHybrid\n\
                     model name\t: roket x86_64 Multi-ABI Virtual CPU\n\
                     cpu MHz\t\t: 2000.000\n\
                     flags\t\t: fpu sse sse2 syscall nx\n\n",
                    cpu
                ));
            }
            return Ok(s.into_bytes());
        }
        "version" => {
            return Ok(Vec::from(
                &b"Linux version 6.6.0-roket (roket@hybrid) #1 SMP PREEMPT\n"[..],
            ));
        }
        "mounts" => {
            let mut s = String::from(
                "fat32 / vfat rw 0 0\n\
                 devfs /dev devtmpfs rw 0 0\n\
                 proc /proc proc rw 0 0\n\
                 tmpfs /tmp tmpfs rw 0 0\n\
                 fat32 /c vfat rw 0 0\n",
            );
            if ext4::is_mounted() {
                s.push_str("ext4 /mnt/ext4 ext4 rw 0 0\n");
            }
            return Ok(s.into_bytes());
        }
        _ => {}
    }

    let Some((head, leaf)) = rel.split_once('/') else {
        if resolve_proc_target(rel).is_some() {
            return Err(KernelError::InvalidArgument);
        }
        return Err(KernelError::NotFound);
    };
    let proc = resolve_proc_target(head).ok_or(KernelError::NotFound)?;
    match leaf {
        "status" => {
            let exe = proc.exe_path.lock_irqsave().clone();
            let name = exe
                .rsplit('/')
                .next()
                .filter(|n| !n.is_empty())
                .unwrap_or("roket-task");
            let threads = proc.live_threads.load(Ordering::Acquire);
            let s = format!(
                "Name:\t{}\nState:\tR (running)\nTgid:\t{}\nPid:\t{}\nThreads:\t{}\n",
                name, proc.pid.0, proc.pid.0, threads
            );
            Ok(s.into_bytes())
        }
        "cmdline" => {
            let mut exe = proc.exe_path.lock_irqsave().clone().into_bytes();
            exe.push(0);
            Ok(exe)
        }
        "maps" => {
            let vmas = proc.address_space.lock_irqsave().snapshot_vmas();
            let mut out = String::new();
            for (start, end, perms, off) in vmas {
                let r = if perms.contains(crate::mm::vma::VmaPerms::READ) { 'r' } else { '-' };
                let w = if perms.contains(crate::mm::vma::VmaPerms::WRITE) { 'w' } else { '-' };
                let x = if perms.contains(crate::mm::vma::VmaPerms::EXEC) { 'x' } else { '-' };
                let tag = if end == 0x0000_7FFF_F000_4000 {
                    "                   [stack]"
                } else {
                    ""
                };
                let _ = writeln!(
                    out,
                    "{:012x}-{:012x} {}{}{}p {:08x} 00:00 0{}",
                    start, end, r, w, x, off, tag
                );
            }
            Ok(out.into_bytes())
        }
        "exe" => {
            let exe = proc.exe_path.lock_irqsave().clone();
            if exe.is_empty() {
                return Err(KernelError::NotFound);
            }
            read_all(&exe)
        }
        _ => Err(KernelError::NotFound),
    }
}

/// Resolves a virtual symbolic link (such as `/proc/self/exe` or `/proc/self/cwd`).
pub fn read_link(path: &str) -> Result<String, KernelError> {
    let norm = normalize_path(path);
    if let (MountBackend::ProcFs, rel) = resolve_mount(&norm) {
        if let Some((head, leaf)) = rel.split_once('/') {
            let proc = resolve_proc_target(head).ok_or(KernelError::NotFound)?;
            match leaf {
                "exe" => {
                    let exe = proc.exe_path.lock_irqsave().clone();
                    if exe.is_empty() {
                        return Err(KernelError::NotFound);
                    }
                    return Ok(exe);
                }
                "cwd" => return Ok(proc.cwd.lock_irqsave().clone()),
                "maps" | "status" | "cmdline" => return Err(KernelError::InvalidArgument),
                _ => return Err(KernelError::NotFound),
            }
        }
        if is_procfs_dir(rel) || matches!(rel, "meminfo" | "cpuinfo" | "version" | "mounts") {
            return Err(KernelError::InvalidArgument);
        }
        return Err(KernelError::NotFound);
    }

    if is_dir(&norm) || open_file(&norm, false, false, false).is_ok() {
        Err(KernelError::InvalidArgument)
    } else {
        Err(KernelError::NotFound)
    }
}

/// Returns `true` if `path` refers to an existing directory in any mounted VFS backend.
pub fn is_dir(path: &str) -> bool {
    let norm = normalize_path(path);
    match resolve_mount(&norm) {
        (MountBackend::DevFs, rel) => rel.is_empty() || rel == "input" || rel == "pts",
        (MountBackend::ProcFs, rel) => is_procfs_dir(rel),
        (MountBackend::TmpFs, rel) => TMPFS.lock_irqsave().is_dir(rel),
        (MountBackend::Ext4, rel) => ext4::is_dir(rel),
        (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _) => {
            (norm == "/mnt" && ext4::is_mounted()) || fat32::list_dir(&norm).is_ok()
        }
    }
}

/// Reads the entire byte contents of a regular file from any mounted VFS backend (`TmpFs` or `FAT32`).
pub fn read_all(path: &str) -> Result<Vec<u8>, KernelError> {
    let norm = normalize_path(path);
    match resolve_mount(&norm) {
        (MountBackend::DevFs, _) => Err(KernelError::InvalidArgument),
        (MountBackend::ProcFs, rel) => generate_procfs_bytes(rel),
        (MountBackend::TmpFs, rel) => {
            let tmp = TMPFS.lock_irqsave();
            if tmp.is_dir(rel) {
                return Err(KernelError::InvalidArgument);
            }
            let (_, backing) = tmp
                .files
                .iter()
                .find(|(p, _)| p == rel)
                .ok_or(KernelError::NotFound)?;
            let bytes = backing.lock_irqsave().clone();
            Ok(bytes)
        }
        (MountBackend::Ext4, rel) => ext4::read_file(rel),
        (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _) => fat32::read_file(&norm),
    }
}

fn open_devfs(rel: &str) -> Result<Arc<dyn KernelObject>, KernelError> {
    match rel {
        "" | "input" | "pts" | "dri" => Err(KernelError::InvalidArgument),
        "null" => Ok(Arc::new(NullDeviceObject)),
        "zero" => Ok(Arc::new(ZeroDeviceObject)),
        "ptmx" => crate::object::pty::allocate_pty(),
        "fb0" => {
            if crate::drivers::virtio_gpu::dimensions().is_none() {
                return Err(KernelError::NotFound);
            }
            Ok(Arc::new(FramebufferObject::new()))
        }
        "dri/card0" => {
            if crate::drivers::drm::dimensions().is_none() {
                return Err(KernelError::NotFound);
            }
            Ok(Arc::new(crate::drivers::drm::DrmCardObject::new()))
        }
        "roket-surfaces" => Ok(Arc::new(crate::drivers::compositor::SurfacesBridgeObject)),
        "input/event0" => Ok(Arc::new(InputEventDeviceObject)),
        other => {
            if let Some(id_str) = other.strip_prefix("input/event") {
                let id: usize = id_str.parse().map_err(|_| KernelError::NotFound)?;
                let virtio_count = crate::drivers::virtio_input::device_count();
                if id >= 1 && id - 1 < virtio_count {
                    return Ok(Arc::new(crate::drivers::virtio_input::VirtioInputNode::new(id - 1)));
                }
                let xhci_idx = id.saturating_sub(1 + virtio_count);
                if id >= 1 + virtio_count && xhci_idx < crate::drivers::xhci::hid_device_count() {
                    return Ok(Arc::new(crate::drivers::xhci::XhciInputNode::new(xhci_idx)));
                }
                return Err(KernelError::NotFound);
            }
            if let Some(id_str) = other.strip_prefix("pts/") {
                let id: u32 = id_str.parse().map_err(|_| KernelError::NotFound)?;
                return crate::object::pty::open_pty_slave(id);
            }
            Err(KernelError::NotFound)
        }
    }
}

fn open_tmpfs(
    rel: &str,
    create: bool,
    truncate: bool,
    writable: bool,
) -> Result<Arc<dyn KernelObject>, KernelError> {
    let mut tmp = TMPFS.lock_irqsave();
    if tmp.is_dir(rel) {
        return Err(KernelError::InvalidArgument);
    }
    if let Some((_, backing)) = tmp.files.iter().find(|(p, _)| p == rel) {
        if truncate && writable {
            backing.lock_irqsave().clear();
            let mut full = String::from("/tmp/");
            full.push_str(rel);
            let obj = Arc::new(FileObject::from_shared(Arc::clone(backing), writable));
            drop(tmp);
            crate::object::fswatch::notify(&full, crate::object::fswatch::FS_EVENT_MODIFY);
            return Ok(obj);
        }
        return Ok(Arc::new(FileObject::from_shared(
            Arc::clone(backing),
            writable,
        )));
    }
    if create && writable {
        if !tmp.parent_is_dir(rel) {
            return Err(KernelError::NotFound);
        }
        let backing = Arc::new(SpinLock::new(Vec::new()));
        tmp.files.push((String::from(rel), Arc::clone(&backing)));
        drop(tmp);
        let mut full = String::from("/tmp/");
        full.push_str(rel);
        crate::object::fswatch::notify(&full, crate::object::fswatch::FS_EVENT_CREATE);
        return Ok(Arc::new(FileObject::from_shared(backing, true)));
    }
    Err(KernelError::NotFound)
}

fn flush_persist_file(path: &str, data: &[u8]) -> Result<(), KernelError> {
    if let Some(rel) = path.strip_prefix("/mnt/ext4/") {
        ext4::write_file(rel, data)
    } else {
        fat32::write_file(path, data)
    }
}

fn open_fat32(
    norm: String,
    create: bool,
    truncate: bool,
    writable: bool,
) -> Result<Arc<dyn KernelObject>, KernelError> {
    match fat32::read_file(&norm) {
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
    }
}

/// Opens a file or device node through the unified VFS mount table.
pub fn open_file(
    path: &str,
    create: bool,
    truncate: bool,
    writable: bool,
) -> Result<Arc<dyn KernelObject>, KernelError> {
    let norm = normalize_path(path);
    match resolve_mount(&norm) {
        (MountBackend::DevFs, rel) => {
            if create && !matches!(rel, "null" | "zero" | "fb0" | "input/event0") {
                return Err(KernelError::PermissionDenied);
            }
            open_devfs(rel)
        }
        (MountBackend::ProcFs, rel) => {
            if writable || create || truncate {
                return Err(KernelError::PermissionDenied);
            }
            let bytes = generate_procfs_bytes(rel)?;
            Ok(Arc::new(FileObject::new(bytes)))
        }
        (MountBackend::TmpFs, rel) => open_tmpfs(rel, create, truncate, writable),
        (MountBackend::Ext4, rel) => {
            match ext4::read_file(rel) {
                Ok(disk_bytes) => {
                    if writable {
                        let initial = if truncate { Vec::new() } else { disk_bytes };
                        if truncate {
                            ext4::write_file(rel, &initial)?;
                        }
                        Ok(Arc::new(FileObject::new_persistent(norm, initial)))
                    } else {
                        Ok(Arc::new(FileObject::new(disk_bytes)))
                    }
                }
                Err(KernelError::NotFound) if create && writable => {
                    ext4::write_file(rel, &[])?;
                    crate::object::fswatch::notify(&norm, crate::object::fswatch::FS_EVENT_CREATE);
                    Ok(Arc::new(FileObject::new_persistent(norm, Vec::new())))
                }
                Err(err) => Err(err),
            }
        }
        (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _) => {
            open_fat32(norm, create, truncate, writable)
        }
    }
}

/// Creates a new directory in the mounted VFS backend (`TmpFs` or persistent `FAT32`).
pub fn create_dir(path: &str) -> Result<(), KernelError> {
    let norm = normalize_path(path);
    if is_mount_root(&norm) {
        return Err(KernelError::AlreadyExists);
    }
    match resolve_mount(&norm) {
        (MountBackend::DevFs | MountBackend::ProcFs | MountBackend::Ext4, _) => {
            Err(KernelError::PermissionDenied)
        }
        (MountBackend::TmpFs, rel) => {
            let mut tmp = TMPFS.lock_irqsave();
            if tmp.is_dir(rel) || tmp.files.iter().any(|(p, _)| p == rel) {
                return Err(KernelError::AlreadyExists);
            }
            if !tmp.parent_is_dir(rel) {
                return Err(KernelError::NotFound);
            }
            tmp.dirs.push(String::from(rel));
            drop(tmp);
            crate::object::fswatch::notify(&norm, crate::object::fswatch::FS_EVENT_CREATE);
            Ok(())
        }
        (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _) => {
            fat32::create_dir(&norm)?;
            crate::object::fswatch::notify(&norm, crate::object::fswatch::FS_EVENT_CREATE);
            Ok(())
        }
    }
}

/// Removes a file or empty directory from the mounted VFS backend (`TmpFs` or persistent `FAT32`).
pub fn remove(path: &str) -> Result<(), KernelError> {
    let norm = normalize_path(path);
    if is_mount_root(&norm) {
        return Err(KernelError::PermissionDenied);
    }
    match resolve_mount(&norm) {
        (MountBackend::DevFs | MountBackend::ProcFs | MountBackend::Ext4, _) => {
            Err(KernelError::PermissionDenied)
        }
        (MountBackend::TmpFs, rel) => {
            let mut tmp = TMPFS.lock_irqsave();
            if let Some(idx) = tmp.files.iter().position(|(p, _)| p == rel) {
                tmp.files.remove(idx);
                drop(tmp);
                crate::object::fswatch::notify(&norm, crate::object::fswatch::FS_EVENT_DELETE);
                return Ok(());
            }
            if let Some(idx) = tmp.dirs.iter().position(|d| d == rel) {
                let mut child_prefix = String::from(rel);
                child_prefix.push('/');
                let has_children = tmp.dirs.iter().any(|d| d.starts_with(&child_prefix))
                    || tmp.files.iter().any(|(f, _)| f.starts_with(&child_prefix));
                if has_children {
                    return Err(KernelError::Busy);
                }
                tmp.dirs.remove(idx);
                return Ok(());
            }
            Err(KernelError::NotFound)
        }
        (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _) => {
            fat32::remove_entry(&norm)?;
            crate::object::fswatch::notify(&norm, crate::object::fswatch::FS_EVENT_DELETE);
            Ok(())
        }
    }
}

/// Renames or moves a file or directory within the same mounted backing store.
pub fn rename(old_path: &str, new_path: &str, replace_existing: bool) -> Result<(), KernelError> {
    let old_norm = normalize_path(old_path);
    let new_norm = normalize_path(new_path);
    if is_mount_root(&old_norm) || is_mount_root(&new_norm) {
        return Err(KernelError::InvalidArgument);
    }
    let mut old_dir_prefix = old_norm.clone();
    old_dir_prefix.push('/');
    if new_norm.starts_with(&old_dir_prefix) {
        return Err(KernelError::InvalidArgument);
    }

    match (resolve_mount(&old_norm), resolve_mount(&new_norm)) {
        ((MountBackend::DevFs | MountBackend::ProcFs, _), _)
        | (_, (MountBackend::DevFs | MountBackend::ProcFs, _)) => {
            Err(KernelError::PermissionDenied)
        }
        ((MountBackend::TmpFs, old_rel), (MountBackend::TmpFs, new_rel)) => {
            let mut tmp = TMPFS.lock_irqsave();
            if old_rel == new_rel {
                if tmp.is_dir(old_rel) || tmp.files.iter().any(|(p, _)| p == old_rel) {
                    return Ok(());
                }
                return Err(KernelError::NotFound);
            }
            if !tmp.parent_is_dir(new_rel) {
                return Err(KernelError::NotFound);
            }
            let old_is_file = tmp.files.iter().position(|(p, _)| p == old_rel);
            let old_is_dir = tmp.dirs.iter().position(|d| d == old_rel);
            if old_is_file.is_none() && old_is_dir.is_none() {
                return Err(KernelError::NotFound);
            }

            let dst_file = tmp.files.iter().position(|(p, _)| p == new_rel);
            let dst_dir = tmp.dirs.iter().position(|d| d == new_rel);
            if dst_file.is_some() || dst_dir.is_some() {
                if !replace_existing {
                    return Err(KernelError::AlreadyExists);
                }
                if old_is_file.is_some() != dst_file.is_some() {
                    return Err(KernelError::InvalidArgument);
                }
                if let Some(d_idx) = dst_dir {
                    let mut cpref = String::from(new_rel);
                    cpref.push('/');
                    let non_empty = tmp.dirs.iter().any(|d| d.starts_with(&cpref))
                        || tmp.files.iter().any(|(f, _)| f.starts_with(&cpref));
                    if non_empty {
                        return Err(KernelError::Busy);
                    }
                    tmp.dirs.remove(d_idx);
                } else if let Some(f_idx) = dst_file {
                    tmp.files.remove(f_idx);
                }
            }

            if let Some(src_f_idx) = tmp.files.iter().position(|(p, _)| p == old_rel) {
                tmp.files[src_f_idx].0 = String::from(new_rel);
                drop(tmp);
                crate::object::fswatch::notify(&old_norm, crate::object::fswatch::FS_EVENT_DELETE);
                crate::object::fswatch::notify(&new_norm, crate::object::fswatch::FS_EVENT_MOVED_TO);
                return Ok(());
            }
            if let Some(src_d_idx) = tmp.dirs.iter().position(|d| d == old_rel) {
                let mut old_pref = String::from(old_rel);
                old_pref.push('/');
                let mut new_pref = String::from(new_rel);
                new_pref.push('/');
                tmp.dirs[src_d_idx] = String::from(new_rel);
                for d in &mut tmp.dirs {
                    if let Some(rest) = d.strip_prefix(&old_pref) {
                        let mut updated = new_pref.clone();
                        updated.push_str(rest);
                        *d = updated;
                    }
                }
                for (f, _) in &mut tmp.files {
                    if let Some(rest) = f.strip_prefix(&old_pref) {
                        let mut updated = new_pref.clone();
                        updated.push_str(rest);
                        *f = updated;
                    }
                }
                return Ok(());
            }
            Err(KernelError::NotFound)
        }
        (
            (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _),
            (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _),
        ) => fat32::rename_entry(&old_norm, &new_norm, replace_existing),
        _ => Err(KernelError::CrossDevice),
    }
}

/// Truncates or zero-extends a regular file by path to `new_len` bytes.
pub fn truncate_path(path: &str, new_len: u64) -> Result<(), KernelError> {
    let norm = normalize_path(path);
    let target_len = usize::try_from(new_len).map_err(|_| KernelError::OutOfMemory)?;
    match resolve_mount(&norm) {
        (MountBackend::DevFs | MountBackend::ProcFs | MountBackend::Ext4, _) => {
            Err(KernelError::InvalidArgument)
        }
        (MountBackend::TmpFs, rel) => {
            let tmp = TMPFS.lock_irqsave();
            if tmp.is_dir(rel) {
                return Err(KernelError::InvalidArgument);
            }
            let (_, backing) = tmp
                .files
                .iter()
                .find(|(p, _)| p == rel)
                .ok_or(KernelError::NotFound)?;
            backing.lock_irqsave().resize(target_len, 0);
            Ok(())
        }
        (MountBackend::Fat32Subtree | MountBackend::Fat32Root, _) => {
            fat32::truncate_file(&norm, new_len)
        }
    }
}

fn list_tmpfs_dir(rel: &str) -> Result<Vec<(String, bool)>, KernelError> {
    let tmp = TMPFS.lock_irqsave();
    if !tmp.is_dir(rel) {
        return Err(KernelError::NotFound);
    }
    let mut entries: Vec<(String, bool)> = Vec::new();
    let prefix = if rel.is_empty() {
        String::new()
    } else {
        let mut s = String::from(rel);
        s.push('/');
        s
    };
    for d in &tmp.dirs {
        let Some(rest) = d.strip_prefix(&prefix) else {
            continue;
        };
        if !rest.is_empty() && !rest.contains('/') {
            entries.push((String::from(rest), true));
        }
    }
    for (f, _) in &tmp.files {
        let Some(rest) = f.strip_prefix(&prefix) else {
            continue;
        };
        if !rest.is_empty() && !rest.contains('/') {
            entries.push((String::from(rest), false));
        }
    }
    Ok(entries)
}

/// Opens a directory for listing through the unified VFS mount table.
pub fn open_dir(path: &str) -> Result<Arc<DirObject>, KernelError> {
    let norm = normalize_path(path);
    let entries = match resolve_mount(&norm) {
        (MountBackend::DevFs, rel) => match rel {
            "" => vec![
                (String::from("null"), false),
                (String::from("zero"), false),
                (String::from("fb0"), false),
                (String::from("ptmx"), false),
                (String::from("pts"), true),
                (String::from("input"), true),
                (String::from("dri"), true),
            ],
            "dri" => vec![(String::from("card0"), false)],
            "input" => {
                let mut v = vec![(String::from("event0"), false)];
                let virtio_count = crate::drivers::virtio_input::device_count();
                for i in 0..virtio_count {
                    v.push((format!("event{}", i + 1), false));
                }
                for i in 0..crate::drivers::xhci::hid_device_count() {
                    v.push((format!("event{}", virtio_count + i + 1), false));
                }
                v
            }
            "pts" => crate::object::pty::list_active_ptys()
                .into_iter()
                .map(|id| (format!("{}", id), false))
                .collect(),
            _ => return Err(KernelError::NotFound),
        },
        (MountBackend::ProcFs, rel) => {
            if rel.is_empty() {
                let mut v = vec![
                    (String::from("self"), true),
                    (String::from("cpuinfo"), false),
                    (String::from("meminfo"), false),
                    (String::from("version"), false),
                    (String::from("mounts"), false),
                ];
                if let Some(cur) = crate::task::current_process() {
                    v.push((format!("{}", cur.pid.0), true));
                }
                v
            } else if resolve_proc_target(rel).is_some() {
                vec![
                    (String::from("exe"), false),
                    (String::from("cwd"), true),
                    (String::from("maps"), false),
                    (String::from("status"), false),
                    (String::from("cmdline"), false),
                ]
            } else {
                return Err(KernelError::NotFound);
            }
        }
        (MountBackend::TmpFs, rel) => list_tmpfs_dir(rel)?,
        (MountBackend::Ext4, rel) => ext4::list_dir(rel)?,
        (MountBackend::Fat32Subtree, _) => fat32::list_dir(&norm)?,
        (MountBackend::Fat32Root, _) => {
            if norm == "/mnt" && ext4::is_mounted() {
                vec![(String::from("ext4"), true)]
            } else {
                let mut list = fat32::list_dir(&norm)?;
                if norm == "/" {
                    for synthetic in ["dev", "proc", "tmp", "c"] {
                        let exists = list
                            .iter()
                            .any(|(name, _)| name.eq_ignore_ascii_case(synthetic));
                        if !exists {
                            list.push((String::from(synthetic), true));
                        }
                    }
                    if ext4::is_mounted()
                        && !list.iter().any(|(name, _)| name.eq_ignore_ascii_case("mnt"))
                    {
                        list.push((String::from("mnt"), true));
                    }
                }
                list
            }
        }
    };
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
            flush_persist_file(path, &data)?;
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

    fn pread(&self, offset: u64, buf: &mut [u8]) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let Ok(off) = usize::try_from(offset) else {
            return Ok(0);
        };
        let data = self.data.lock_irqsave();
        if off >= data.len() {
            return Ok(0);
        }
        let n = buf.len().min(data.len() - off);
        buf[..n].copy_from_slice(&data[off..off + n]);
        Ok(n)
    }

    fn pwrite(&self, offset: u64, buf: &[u8]) -> Result<usize, KernelError> {
        if !self.writable {
            return Err(KernelError::PermissionDenied);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let off = usize::try_from(offset).map_err(|_| KernelError::OutOfMemory)?;
        let mut data = self.data.lock_irqsave();
        let end = off.checked_add(buf.len()).ok_or(KernelError::OutOfMemory)?;
        if end > data.len() {
            data.resize(end, 0);
        }
        data[off..end].copy_from_slice(buf);
        if let Some(ref path) = self.persist_path {
            flush_persist_file(path, &data)?;
        }
        Ok(buf.len())
    }

    fn is_writable_file(&self) -> bool {
        self.writable
    }

    fn truncate(&self, new_len: u64) -> Result<(), KernelError> {
        if !self.writable {
            return Err(KernelError::PermissionDenied);
        }
        let target_len = usize::try_from(new_len).map_err(|_| KernelError::OutOfMemory)?;
        let mut data = self.data.lock_irqsave();
        if let Some(ref path) = self.persist_path {
            let _ = u32::try_from(target_len).map_err(|_| KernelError::OutOfMemory)?;
            data.resize(target_len, 0);
            flush_persist_file(path, &data)?;
        } else {
            data.resize(target_len, 0);
        }
        Ok(())
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::File,
            size: self.data.lock_irqsave().len() as u64,
        }
    }
}

/// Neutral `/dev/null` character device node.
pub struct NullDeviceObject;

impl KernelObject for NullDeviceObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn read(&self, _buf: &mut [u8]) -> Result<usize, KernelError> {
        Ok(0)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        Ok(buf.len())
    }

    fn seek(&self, _pos: SeekFrom) -> Result<u64, KernelError> {
        Ok(0)
    }

    fn pread(&self, _offset: u64, _buf: &mut [u8]) -> Result<usize, KernelError> {
        Ok(0)
    }

    fn pwrite(&self, _offset: u64, buf: &[u8]) -> Result<usize, KernelError> {
        Ok(buf.len())
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::File,
            size: 0,
        }
    }
}

/// Neutral `/dev/zero` character device node.
pub struct ZeroDeviceObject;

impl KernelObject for ZeroDeviceObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        buf.fill(0);
        Ok(buf.len())
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        Ok(buf.len())
    }

    fn seek(&self, _pos: SeekFrom) -> Result<u64, KernelError> {
        Ok(0)
    }

    fn pread(&self, _offset: u64, buf: &mut [u8]) -> Result<usize, KernelError> {
        buf.fill(0);
        Ok(buf.len())
    }

    fn pwrite(&self, _offset: u64, buf: &[u8]) -> Result<usize, KernelError> {
        Ok(buf.len())
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::File,
            size: 0,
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

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        let mut pos = self.cursor.lock_irqsave();
        let n = crate::drivers::virtio_gpu::read_pixels_at(*pos, buf)?;
        *pos = pos.saturating_add(n);
        Ok(n)
    }

    fn pread(&self, offset: u64, buf: &mut [u8]) -> Result<usize, KernelError> {
        let off = usize::try_from(offset).map_err(|_| KernelError::InvalidArgument)?;
        crate::drivers::virtio_gpu::read_pixels_at(off, buf)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        let mut pos = self.cursor.lock_irqsave();
        let n = crate::drivers::virtio_gpu::write_pixels_at(*pos, buf)?;
        *pos = pos.saturating_add(n);
        Ok(n)
    }

    fn pwrite(&self, offset: u64, buf: &[u8]) -> Result<usize, KernelError> {
        let off = usize::try_from(offset).map_err(|_| KernelError::InvalidArgument)?;
        crate::drivers::virtio_gpu::write_pixels_at(off, buf)
    }

    fn is_writable_file(&self) -> bool {
        true
    }

    fn device_frames(
        &self,
        page_offset: usize,
        page_count: usize,
    ) -> Option<alloc::vec::Vec<crate::mm::PhysAddr>> {
        crate::drivers::virtio_gpu::fb_frames_slice(page_offset, page_count)
    }

    fn sync_device(&self) -> Result<(), KernelError> {
        crate::drivers::virtio_gpu::flush_all()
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

/// Pointer event stream device (`/dev/input/event0`, 24-byte event records).
struct InputEventDeviceObject;

impl KernelObject for InputEventDeviceObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn poll_status(&self) -> (bool, bool) {
        (crate::drivers::mouse::has_events(), true)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.len() < 24 {
            return Err(KernelError::InvalidArgument);
        }
        let max_records = buf.len() / 24;
        loop {
            let mut written = 0usize;
            for idx in 0..max_records {
                let Some(ev) = crate::drivers::mouse::pop_event() else {
                    break;
                };
                let sec = (ev.timestamp_ns / 1_000_000_000) as i64;
                let usec = ((ev.timestamp_ns % 1_000_000_000) / 1_000) as i64;
                let (ev_type, ev_code, ev_val): (u16, u16, i32) = match ev.kind {
                    crate::drivers::mouse::PointerEventKind::Sync => (0, 0, 0),
                    crate::drivers::mouse::PointerEventKind::RelX(dx) => (2, 0, dx),
                    crate::drivers::mouse::PointerEventKind::RelY(dy) => (2, 1, dy),
                    crate::drivers::mouse::PointerEventKind::Button { button, pressed } => {
                        (1, 0x110u16 + u16::from(button), i32::from(pressed))
                    }
                };
                let dst = &mut buf[idx * 24..(idx + 1) * 24];
                dst[0..8].copy_from_slice(&sec.to_le_bytes());
                dst[8..16].copy_from_slice(&usec.to_le_bytes());
                dst[16..18].copy_from_slice(&ev_type.to_le_bytes());
                dst[18..20].copy_from_slice(&ev_code.to_le_bytes());
                dst[20..24].copy_from_slice(&ev_val.to_le_bytes());
                written += 24;
            }
            if written > 0 {
                return Ok(written);
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            crate::task::yield_now();
        }
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        if buf.len() < 24 || (buf.len() % 24) != 0 {
            return Err(KernelError::InvalidArgument);
        }
        let records = buf.len() / 24;
        for idx in 0..records {
            let rec = &buf[idx * 24..(idx + 1) * 24];
            let ev_type = u16::from_le_bytes([rec[16], rec[17]]);
            let ev_code = u16::from_le_bytes([rec[18], rec[19]]);
            let ev_val = i32::from_le_bytes([rec[20], rec[21], rec[22], rec[23]]);
            let kind = match (ev_type, ev_code) {
                (0, 0) => crate::drivers::mouse::PointerEventKind::Sync,
                (2, 0) => crate::drivers::mouse::PointerEventKind::RelX(ev_val),
                (2, 1) => crate::drivers::mouse::PointerEventKind::RelY(ev_val),
                (1, 0x110..=0x112) => crate::drivers::mouse::PointerEventKind::Button {
                    button: (ev_code - 0x110) as u8,
                    pressed: ev_val != 0,
                },
                _ => continue,
            };
            crate::drivers::mouse::inject_event(kind);
        }
        Ok(buf.len())
    }

    fn input_device_info(&self) -> Option<(String, bool)> {
        Some((String::from("PS/2 Mouse"), false))
    }
}
