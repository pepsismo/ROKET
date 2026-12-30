//! Anonymous RAM-backed shared file object (`memfd_create`), supporting zero-copy
//! `mmap(MAP_SHARED)` across processes when passed via `LocalEndpointObject` handles.

use alloc::vec::Vec;

use crate::error::KernelError;
use crate::mm::{PAGE_SIZE, PhysAddr, frame, phys_to_virt};
use crate::object::{KernelObject, ObjectKind, ObjectMeta, SeekFrom};
use crate::sync::spinlock::SpinLock;

const MAX_MEMFD_BYTES: usize = 16 * 1024 * 1024; // 16 MiB cap per memfd

pub struct MemFdObject {
    frames: SpinLock<Vec<PhysAddr>>,
    len: SpinLock<usize>,
    cursor: SpinLock<usize>,
}

impl Drop for MemFdObject {
    fn drop(&mut self) {
        let frames = self.frames.lock_irqsave();
        for &p in frames.iter() {
            let _ = frame::dealloc_frame(p);
        }
    }
}

impl MemFdObject {
    pub fn new() -> Self {
        Self {
            frames: SpinLock::new(Vec::new()),
            len: SpinLock::new(0),
            cursor: SpinLock::new(0),
        }
    }

    fn ensure_pages(frames: &mut Vec<PhysAddr>, needed_pages: usize) -> Result<(), KernelError> {
        while frames.len() < needed_pages {
            let p = frame::alloc_zeroed_frame()?;
            frames.push(p);
        }
        Ok(())
    }

    fn read_at_inner(&self, offset: usize, dst: &mut [u8]) -> Result<usize, KernelError> {
        let total_len = *self.len.lock_irqsave();
        if offset >= total_len || dst.is_empty() {
            return Ok(0);
        }
        let want = dst.len().min(total_len - offset);
        let frames = self.frames.lock_irqsave();
        let mut done = 0usize;
        while done < want {
            let pos = offset + done;
            let page_idx = pos / PAGE_SIZE;
            let page_off = pos % PAGE_SIZE;
            let chunk = (want - done).min(PAGE_SIZE - page_off);
            if let Some(&phys) = frames.get(page_idx) {
                let va = phys_to_virt(phys)?.as_ptr::<u8>();
                // SAFETY: `phys` is an allocated zeroed 4 KiB frame owned by `self`.
                unsafe {
                    core::ptr::copy_nonoverlapping(va.add(page_off), dst.as_mut_ptr().add(done), chunk);
                }
            } else {
                dst[done..done + chunk].fill(0);
            }
            done += chunk;
        }
        Ok(done)
    }

    fn write_at_inner(&self, offset: usize, src: &[u8]) -> Result<usize, KernelError> {
        if src.is_empty() {
            return Ok(0);
        }
        let end = offset.checked_add(src.len()).ok_or(KernelError::OutOfMemory)?;
        if end > MAX_MEMFD_BYTES {
            return Err(KernelError::OutOfMemory);
        }
        let needed_pages = end.div_ceil(PAGE_SIZE);
        let mut frames = self.frames.lock_irqsave();
        Self::ensure_pages(&mut frames, needed_pages)?;

        let mut done = 0usize;
        while done < src.len() {
            let pos = offset + done;
            let page_idx = pos / PAGE_SIZE;
            let page_off = pos % PAGE_SIZE;
            let chunk = (src.len() - done).min(PAGE_SIZE - page_off);
            let phys = frames[page_idx];
            let va = phys_to_virt(phys)?.as_mut_ptr::<u8>();
            // SAFETY: `phys` is an allocated 4 KiB frame owned by `self` and locked exclusively.
            unsafe {
                core::ptr::copy_nonoverlapping(src.as_ptr().add(done), va.add(page_off), chunk);
            }
            done += chunk;
        }
        drop(frames);

        let mut len = self.len.lock_irqsave();
        if end > *len {
            *len = end;
        }
        Ok(done)
    }
}

impl KernelObject for MemFdObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        let mut cur = self.cursor.lock_irqsave();
        let n = self.read_at_inner(*cur, buf)?;
        *cur = cur.saturating_add(n);
        Ok(n)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        let mut cur = self.cursor.lock_irqsave();
        let n = self.write_at_inner(*cur, buf)?;
        *cur = cur.saturating_add(n);
        Ok(n)
    }

    fn pread(&self, offset: u64, buf: &mut [u8]) -> Result<usize, KernelError> {
        let Ok(off) = usize::try_from(offset) else {
            return Ok(0);
        };
        self.read_at_inner(off, buf)
    }

    fn pwrite(&self, offset: u64, buf: &[u8]) -> Result<usize, KernelError> {
        let off = usize::try_from(offset).map_err(|_| KernelError::InvalidArgument)?;
        self.write_at_inner(off, buf)
    }

    fn seek(&self, pos: SeekFrom) -> Result<u64, KernelError> {
        let mut cur = self.cursor.lock_irqsave();
        let len = *self.len.lock_irqsave();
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

    fn truncate(&self, new_len: u64) -> Result<(), KernelError> {
        let target = usize::try_from(new_len).map_err(|_| KernelError::OutOfMemory)?;
        if target > MAX_MEMFD_BYTES {
            return Err(KernelError::OutOfMemory);
        }
        let needed_pages = target.div_ceil(PAGE_SIZE);
        let mut frames = self.frames.lock_irqsave();
        Self::ensure_pages(&mut frames, needed_pages)?;
        drop(frames);
        *self.len.lock_irqsave() = target;
        Ok(())
    }

    fn is_writable_file(&self) -> bool {
        true
    }

    fn device_frames(&self, page_offset: usize, page_count: usize) -> Option<Vec<PhysAddr>> {
        let end_page = page_offset.checked_add(page_count)?;
        if end_page * PAGE_SIZE > MAX_MEMFD_BYTES {
            return None;
        }
        let mut frames = self.frames.lock_irqsave();
        if frames.len() < end_page {
            Self::ensure_pages(&mut frames, end_page).ok()?;
        }
        let mut out = Vec::with_capacity(page_count);
        for &p in &frames[page_offset..end_page] {
            out.push(p);
        }
        Some(out)
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::File,
            size: *self.len.lock_irqsave() as u64,
        }
    }
}
