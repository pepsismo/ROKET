use core::mem::{offset_of, size_of};
use core::ptr;

use crate::{BinaryImage, BinarySegment, HostError};

pub const MAX_LOAD_SEGMENTS: usize = 16;

const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const EM_X86_64: u16 = 62;
const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;

const DT_NULL: i64 = 0;
const DT_RELA: i64 = 7;
const DT_RELASZ: i64 = 8;
const R_X86_64_RELATIVE: u32 = 8;

const PIE_LOAD_BASE: u64 = 0x0000_0000_4000_0000;

#[repr(C)]
#[derive(Clone, Copy)]
struct Elf64Dyn {
    d_tag: i64,
    d_val: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Elf64Rela {
    r_offset: u64,
    r_info: u64,
    r_addend: i64,
}

const _: () = assert!(size_of::<Elf64Dyn>() == 16);
const _: () = assert!(size_of::<Elf64Rela>() == 24);

const PF_X: u32 = 0x1;
const PF_W: u32 = 0x2;
const PF_R: u32 = 0x4;

const USER_MAX_ADDR: u64 = 0x0000_7FFF_FFFF_FFFF;

/// Linux `Elf64_Ehdr` (`include/uapi/linux/elf.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Elf64Ehdr {
    pub e_ident: [u8; 16],
    pub e_type: u16,
    pub e_machine: u16,
    pub e_version: u32,
    pub e_entry: u64,
    pub e_phoff: u64,
    pub e_shoff: u64,
    pub e_flags: u32,
    pub e_ehsize: u16,
    pub e_phentsize: u16,
    pub e_phnum: u16,
    pub e_shentsize: u16,
    pub e_shnum: u16,
    pub e_shstrndx: u16,
}

/// Linux `Elf64_Phdr` (`include/uapi/linux/elf.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Elf64Phdr {
    pub p_type: u32,
    pub p_flags: u32,
    pub p_offset: u64,
    pub p_vaddr: u64,
    pub p_paddr: u64,
    pub p_filesz: u64,
    pub p_memsz: u64,
    pub p_align: u64,
}

const _: () = assert!(size_of::<Elf64Ehdr>() == 64);
const _: () = assert!(offset_of!(Elf64Ehdr, e_type) == 16);
const _: () = assert!(offset_of!(Elf64Ehdr, e_machine) == 18);
const _: () = assert!(offset_of!(Elf64Ehdr, e_entry) == 24);
const _: () = assert!(offset_of!(Elf64Ehdr, e_phoff) == 32);
const _: () = assert!(offset_of!(Elf64Ehdr, e_ehsize) == 52);
const _: () = assert!(offset_of!(Elf64Ehdr, e_phentsize) == 54);
const _: () = assert!(offset_of!(Elf64Ehdr, e_phnum) == 56);

const _: () = assert!(size_of::<Elf64Phdr>() == 56);
const _: () = assert!(offset_of!(Elf64Phdr, p_flags) == 4);
const _: () = assert!(offset_of!(Elf64Phdr, p_offset) == 8);
const _: () = assert!(offset_of!(Elf64Phdr, p_vaddr) == 16);
const _: () = assert!(offset_of!(Elf64Phdr, p_filesz) == 32);
const _: () = assert!(offset_of!(Elf64Phdr, p_memsz) == 40);
const _: () = assert!(offset_of!(Elf64Phdr, p_align) == 48);

pub fn is_elf_magic(image: &[u8]) -> bool {
    image.len() >= 4 && image[..4] == ELF_MAGIC
}

fn read_struct_unaligned<T: Copy>(bytes: &[u8], offset: usize) -> Option<T> {
    let end = offset.checked_add(size_of::<T>())?;
    if end > bytes.len() {
        return None;
    }
    // SAFETY: Bounds `[offset, offset + size_of::<T>())` were just validated
    // against `bytes.len()`, and `read_unaligned` handles arbitrary alignment.
    let val = unsafe { ptr::read_unaligned(bytes.as_ptr().add(offset) as *const T) };
    Some(val)
}

pub fn parse_elf64<'a>(
    image: &'a [u8],
    bias_override: Option<u64>,
) -> Result<BinaryImage<'a>, HostError> {
    if !is_elf_magic(image) {
        return Err(HostError::InvalidArgument);
    }

    let ehdr: Elf64Ehdr = read_struct_unaligned(image, 0).ok_or(HostError::InvalidArgument)?;

    if ehdr.e_ident[4] != ELFCLASS64 || ehdr.e_ident[5] != ELFDATA2LSB {
        return Err(HostError::NotSupported);
    }
    if (ehdr.e_type != ET_EXEC && ehdr.e_type != ET_DYN) || ehdr.e_machine != EM_X86_64 {
        return Err(HostError::NotSupported);
    }
    let load_bias: u64 = if ehdr.e_type == ET_DYN {
        bias_override.unwrap_or(PIE_LOAD_BASE)
    } else {
        0
    };
    if usize::from(ehdr.e_ehsize) < size_of::<Elf64Ehdr>()
        || usize::from(ehdr.e_phentsize) != size_of::<Elf64Phdr>()
    {
        return Err(HostError::InvalidArgument);
    }
    let entry_ip = ehdr
        .e_entry
        .checked_add(load_bias)
        .ok_or(HostError::BadAddress)?;
    if entry_ip == 0 || entry_ip >= USER_MAX_ADDR {
        return Err(HostError::BadAddress);
    }

    let phoff = usize::try_from(ehdr.e_phoff).map_err(|_| HostError::InvalidArgument)?;
    let phentsize = usize::from(ehdr.e_phentsize);
    let phnum = usize::from(ehdr.e_phnum);
    let ph_table_bytes = phnum
        .checked_mul(phentsize)
        .ok_or(HostError::InvalidArgument)?;
    let ph_table_end = phoff
        .checked_add(ph_table_bytes)
        .ok_or(HostError::InvalidArgument)?;
    if ph_table_end > image.len() {
        return Err(HostError::InvalidArgument);
    }

    let mut segments: [Option<BinarySegment<'a>>; MAX_LOAD_SEGMENTS] = [None; MAX_LOAD_SEGMENTS];
    let mut segment_count = 0usize;
    let mut entry_in_exec_segment = false;
    let mut max_vaddr: u64 = 0;
    let mut first_load_base: Option<u64> = None;
    let mut dyn_file_range: Option<(usize, usize)> = None;
    let mut interp_path: Option<&'a str> = None;

    for i in 0..phnum {
        let entry_off = phoff + i * phentsize;
        let phdr: Elf64Phdr =
            read_struct_unaligned(image, entry_off).ok_or(HostError::InvalidArgument)?;
        if phdr.p_type == PT_INTERP && phdr.p_filesz > 1 {
            let start = usize::try_from(phdr.p_offset).map_err(|_| HostError::InvalidArgument)?;
            let len = usize::try_from(phdr.p_filesz).map_err(|_| HostError::InvalidArgument)?;
            let end = start.checked_add(len).ok_or(HostError::InvalidArgument)?;
            if end > image.len() {
                return Err(HostError::InvalidArgument);
            }
            let raw = &image[start..end];
            let nul_pos = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            let s = core::str::from_utf8(&raw[..nul_pos]).map_err(|_| HostError::InvalidArgument)?;
            if !s.is_empty() {
                interp_path = Some(s);
            }
            continue;
        }
        if phdr.p_type == PT_DYNAMIC && phdr.p_filesz > 0 {
            let start = usize::try_from(phdr.p_offset).map_err(|_| HostError::InvalidArgument)?;
            let len = usize::try_from(phdr.p_filesz).map_err(|_| HostError::InvalidArgument)?;
            if start.checked_add(len).is_some_and(|e| e <= image.len()) {
                dyn_file_range = Some((start, len));
            }
            continue;
        }
        if phdr.p_type != PT_LOAD || phdr.p_memsz == 0 {
            continue;
        }
        if phdr.p_filesz > phdr.p_memsz {
            return Err(HostError::InvalidArgument);
        }

        let writable = (phdr.p_flags & PF_W) != 0;
        let executable = (phdr.p_flags & PF_X) != 0;
        let readable = (phdr.p_flags & PF_R) != 0;

        // Enforce W^X on ELF segments.
        if writable && executable {
            return Err(HostError::PermissionDenied);
        }

        let vaddr = phdr
            .p_vaddr
            .checked_add(load_bias)
            .ok_or(HostError::BadAddress)?;
        let vaddr_end = vaddr
            .checked_add(phdr.p_memsz)
            .ok_or(HostError::BadAddress)?;
        if vaddr == 0 || vaddr_end > USER_MAX_ADDR {
            return Err(HostError::BadAddress);
        }

        let file_start = usize::try_from(phdr.p_offset).map_err(|_| HostError::InvalidArgument)?;
        let file_len = usize::try_from(phdr.p_filesz).map_err(|_| HostError::InvalidArgument)?;
        let file_end = file_start
            .checked_add(file_len)
            .ok_or(HostError::InvalidArgument)?;
        if file_end > image.len() {
            return Err(HostError::InvalidArgument);
        }

        if first_load_base.is_none() && phdr.p_offset == 0 {
            first_load_base = Some(vaddr);
        }
        if vaddr_end > max_vaddr {
            max_vaddr = vaddr_end;
        }

        if executable && entry_ip >= vaddr && entry_ip < vaddr_end {
            entry_in_exec_segment = true;
        }

        if segment_count >= MAX_LOAD_SEGMENTS {
            return Err(HostError::OutOfMemory);
        }
        segments[segment_count] = Some(BinarySegment {
            vaddr,
            memsz: phdr.p_memsz,
            data: &image[file_start..file_end],
            readable,
            writable,
            executable,
        });
        segment_count += 1;
    }

    if segment_count == 0 || !entry_in_exec_segment {
        return Err(HostError::InvalidArgument);
    }

    let mut rela_vaddr: u64 = 0;
    let mut rela_size: u64 = 0;
    if load_bias != 0 {
        if let Some((dyn_start, dyn_len)) = dyn_file_range {
            let mut off = 0usize;
            while off + size_of::<Elf64Dyn>() <= dyn_len {
                if let Some(d) = read_struct_unaligned::<Elf64Dyn>(image, dyn_start + off) {
                    if d.d_tag == DT_NULL {
                        break;
                    }
                    if d.d_tag == DT_RELA {
                        rela_vaddr = d.d_val;
                    } else if d.d_tag == DT_RELASZ {
                        rela_size = d.d_val;
                    }
                }
                off += size_of::<Elf64Dyn>();
            }
        }
    }

    let phdr_vaddr = first_load_base
        .unwrap_or(load_bias)
        .saturating_add(ehdr.e_phoff);

    Ok(BinaryImage {
        entry_ip,
        load_bias,
        phdr_vaddr,
        phentsize: ehdr.e_phentsize,
        phnum: ehdr.e_phnum,
        interp_path,
        rela_vaddr,
        rela_size,
        max_vaddr,
        segment_count,
        segments,
    })
}

/// Applies `R_X86_64_RELATIVE` relocations for `ET_DYN` (PIE) ELF64 binaries.
pub fn apply_pie_relocations(
    parsed: &BinaryImage<'_>,
    mut read_bytes: impl FnMut(u64, &mut [u8]) -> Result<(), HostError>,
    mut write_u64: impl FnMut(u64, u64) -> Result<(), HostError>,
) -> Result<usize, HostError> {
    if parsed.load_bias == 0 || parsed.rela_size == 0 {
        return Ok(0);
    }
    let rela_base = parsed
        .load_bias
        .checked_add(parsed.rela_vaddr)
        .ok_or(HostError::BadAddress)?;
    let entry_size = size_of::<Elf64Rela>() as u64;
    let count = parsed.rela_size / entry_size;
    let mut applied = 0usize;

    for i in 0..count {
        let mut raw = [0u8; 24];
        read_bytes(rela_base + i * entry_size, &mut raw)?;
        let r_offset = u64::from_le_bytes([
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
        ]);
        let r_info = u64::from_le_bytes([
            raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
        ]);
        let r_addend = i64::from_le_bytes([
            raw[16], raw[17], raw[18], raw[19], raw[20], raw[21], raw[22], raw[23],
        ]);
        let r_type = (r_info & 0xFFFF_FFFF) as u32;
        if r_type == R_X86_64_RELATIVE {
            let target = parsed
                .load_bias
                .checked_add(r_offset)
                .ok_or(HostError::BadAddress)?;
            let value = parsed.load_bias.wrapping_add(r_addend as u64);
            write_u64(target, value)?;
            applied += 1;
        }
    }

    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_short_or_bad_magic() {
        assert!(!is_elf_magic(b"MZ\x90\x00"));
        assert_eq!(
            parse_elf64(b"not-an-elf", None).unwrap_err(),
            HostError::InvalidArgument
        );
    }

    #[test]
    fn rejects_wx_segment() {
        let mut buf = [0u8; 64 + 56 + 16];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS64;
        buf[5] = ELFDATA2LSB;
        buf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
        buf[18..20].copy_from_slice(&EM_X86_64.to_le_bytes());
        buf[24..32].copy_from_slice(&0x400000u64.to_le_bytes());
        buf[32..40].copy_from_slice(&64u64.to_le_bytes());
        buf[52..54].copy_from_slice(&64u16.to_le_bytes());
        buf[54..56].copy_from_slice(&56u16.to_le_bytes());
        buf[56..58].copy_from_slice(&1u16.to_le_bytes());

        // PT_LOAD with PF_R | PF_W | PF_X (W^X violation)
        buf[64..68].copy_from_slice(&PT_LOAD.to_le_bytes());
        buf[68..72].copy_from_slice(&(PF_R | PF_W | PF_X).to_le_bytes());
        buf[72..80].copy_from_slice(&120u64.to_le_bytes());
        buf[80..88].copy_from_slice(&0x400000u64.to_le_bytes());
        buf[96..104].copy_from_slice(&16u64.to_le_bytes());
        buf[104..112].copy_from_slice(&16u64.to_le_bytes());

        assert_eq!(
            parse_elf64(&buf, None).unwrap_err(),
            HostError::PermissionDenied
        );
    }

    #[test]
    fn parses_pt_interp_and_bias_override() {
        let interp = b"/boot/ld-roket.so\0";
        let mut buf = [0u8; 256];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS64;
        buf[5] = ELFDATA2LSB;
        buf[16..18].copy_from_slice(&ET_DYN.to_le_bytes());
        buf[18..20].copy_from_slice(&EM_X86_64.to_le_bytes());
        buf[24..32].copy_from_slice(&0x1000u64.to_le_bytes()); // e_entry
        buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
        buf[52..54].copy_from_slice(&64u16.to_le_bytes());
        buf[54..56].copy_from_slice(&56u16.to_le_bytes());
        buf[56..58].copy_from_slice(&2u16.to_le_bytes()); // 2 phdrs: PT_INTERP + PT_LOAD

        // Phdr 0: PT_INTERP at file offset 200
        buf[200..200 + interp.len()].copy_from_slice(interp);
        buf[64..68].copy_from_slice(&PT_INTERP.to_le_bytes());
        buf[68..72].copy_from_slice(&PF_R.to_le_bytes());
        buf[72..80].copy_from_slice(&200u64.to_le_bytes());
        buf[96..104].copy_from_slice(&(interp.len() as u64).to_le_bytes());
        buf[104..112].copy_from_slice(&(interp.len() as u64).to_le_bytes());

        // Phdr 1: PT_LOAD RX at vaddr 0x1000, file offset 0, filesz 256
        buf[120..124].copy_from_slice(&PT_LOAD.to_le_bytes());
        buf[124..128].copy_from_slice(&(PF_R | PF_X).to_le_bytes());
        buf[128..136].copy_from_slice(&0u64.to_le_bytes());
        buf[136..144].copy_from_slice(&0x1000u64.to_le_bytes());
        buf[152..160].copy_from_slice(&256u64.to_le_bytes());
        buf[160..168].copy_from_slice(&256u64.to_le_bytes());

        let parsed = parse_elf64(&buf, Some(0x7FFF_B000_0000)).expect("valid ET_DYN with PT_INTERP");
        assert_eq!(parsed.interp_path, Some("/boot/ld-roket.so"));
        assert_eq!(parsed.load_bias, 0x7FFF_B000_0000);
        assert_eq!(parsed.entry_ip, 0x7FFF_B000_1000);
        assert_eq!(parsed.phdr_vaddr, 0x7FFF_B000_1040);
    }
}
