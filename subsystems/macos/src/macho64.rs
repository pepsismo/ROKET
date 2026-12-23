use core::mem::{offset_of, size_of};
use core::ptr;

use crate::{
    BinaryImage, GotSection, HostError, LoadSegment, MAX_GOT_SECTIONS, MAX_LOAD_DYLIBS,
    MAX_LOAD_SEGMENTS, MapPerms, SymtabRegion,
};

pub const MH_MAGIC_64: u32 = 0xFEED_FACF;
pub const CPU_TYPE_X86_64: u32 = 0x0100_0007;
pub const MH_EXECUTE: u32 = 2;
pub const MH_DYLIB: u32 = 6;

pub const LC_SYMTAB: u32 = 0x02;
pub const LC_UNIXTHREAD: u32 = 0x05;
pub const LC_DYSYMTAB: u32 = 0x0B;
pub const LC_LOAD_DYLIB: u32 = 0x0C;
pub const LC_ID_DYLIB: u32 = 0x0D;
pub const LC_SEGMENT_64: u32 = 0x19;
pub const LC_MAIN: u32 = 0x8000_0028;

pub const SECTION_TYPE: u32 = 0x0000_00FF;
pub const S_NON_LAZY_SYMBOL_POINTERS: u32 = 0x06;

pub const N_STAB: u8 = 0xE0;
pub const N_TYPE: u8 = 0x0E;
pub const N_EXT: u8 = 0x01;
pub const N_SECT: u8 = 0x0E;

pub const X86_THREAD_STATE64: u32 = 4;
const X86_THREAD_STATE64_RIP_OFFSET: usize = 16 * 8;
const X86_THREAD_STATE64_MIN_BYTES: usize = 17 * 8;

pub const VM_PROT_READ: u32 = 1;
pub const VM_PROT_WRITE: u32 = 2;
pub const VM_PROT_EXECUTE: u32 = 4;

const MACHO_DIRECT_BASE_MIN: u64 = 0x0001_0000_0000;
const USER_ADDR_MAX: u64 = 0x0000_7FFF_FFFF_F000;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MachHeader64 {
    pub magic: u32,
    pub cputype: u32,
    pub cpusubtype: u32,
    pub filetype: u32,
    pub ncmds: u32,
    pub sizeofcmds: u32,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LoadCommand {
    pub cmd: u32,
    pub cmdsize: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SegmentCommand64 {
    pub cmd: u32,
    pub cmdsize: u32,
    pub segname: [u8; 16],
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub maxprot: u32,
    pub initprot: u32,
    pub nsects: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Section64 {
    pub sectname: [u8; 16],
    pub segname: [u8; 16],
    pub addr: u64,
    pub size: u64,
    pub offset: u32,
    pub align: u32,
    pub reloff: u32,
    pub nreloc: u32,
    pub flags: u32,
    pub reserved1: u32,
    pub reserved2: u32,
    pub reserved3: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EntryPointCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub entryoff: u64,
    pub stacksize: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DylibCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub name_offset: u32,
    pub timestamp: u32,
    pub current_version: u32,
    pub compatibility_version: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SymtabCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub symoff: u32,
    pub nsyms: u32,
    pub stroff: u32,
    pub strsize: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DysymtabCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub ilocalsym: u32,
    pub nlocalsym: u32,
    pub iextdefsym: u32,
    pub nextdefsym: u32,
    pub iundefsym: u32,
    pub nundefsym: u32,
    pub tocoff: u32,
    pub ntoc: u32,
    pub modtaboff: u32,
    pub nmodtab: u32,
    pub extrefsymoff: u32,
    pub nextrefsyms: u32,
    pub indirectsymoff: u32,
    pub nindirectsyms: u32,
    pub extreloff: u32,
    pub nextrel: u32,
    pub locreloff: u32,
    pub nlocrel: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Nlist64 {
    pub n_strx: u32,
    pub n_type: u8,
    pub n_sect: u8,
    pub n_desc: u16,
    pub n_value: u64,
}

const _: () = assert!(size_of::<MachHeader64>() == 32);
const _: () = assert!(size_of::<LoadCommand>() == 8);
const _: () = assert!(size_of::<SegmentCommand64>() == 72);
const _: () = assert!(offset_of!(SegmentCommand64, vmaddr) == 24);
const _: () = assert!(offset_of!(SegmentCommand64, initprot) == 60);
const _: () = assert!(size_of::<Section64>() == 80);
const _: () = assert!(offset_of!(Section64, addr) == 32);
const _: () = assert!(offset_of!(Section64, flags) == 64);
const _: () = assert!(offset_of!(Section64, reserved1) == 68);
const _: () = assert!(size_of::<EntryPointCommand>() == 24);
const _: () = assert!(size_of::<DylibCommand>() == 24);
const _: () = assert!(offset_of!(DylibCommand, name_offset) == 8);
const _: () = assert!(size_of::<SymtabCommand>() == 24);
const _: () = assert!(offset_of!(SymtabCommand, symoff) == 8);
const _: () = assert!(offset_of!(SymtabCommand, stroff) == 16);
const _: () = assert!(size_of::<DysymtabCommand>() == 80);
const _: () = assert!(offset_of!(DysymtabCommand, indirectsymoff) == 56);
const _: () = assert!(offset_of!(DysymtabCommand, nindirectsyms) == 60);
const _: () = assert!(size_of::<Nlist64>() == 16);
const _: () = assert!(offset_of!(Nlist64, n_value) == 8);

fn read_struct<T: Copy>(data: &[u8], offset: usize) -> Result<T, HostError> {
    let end = offset
        .checked_add(size_of::<T>())
        .ok_or(HostError::InvalidArgument)?;
    if end > data.len() {
        return Err(HostError::InvalidArgument);
    }
    // SAFETY: Bounds were checked above and `read_unaligned` handles arbitrary slice alignment.
    Ok(unsafe { ptr::read_unaligned(data.as_ptr().add(offset) as *const T) })
}

fn read_le_u32(data: &[u8], off: usize) -> Result<u32, HostError> {
    let end = off.checked_add(4).ok_or(HostError::InvalidArgument)?;
    if end > data.len() {
        return Err(HostError::InvalidArgument);
    }
    Ok(u32::from_le_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
    ]))
}

fn read_le_u64(data: &[u8], off: usize) -> Result<u64, HostError> {
    let end = off.checked_add(8).ok_or(HostError::InvalidArgument)?;
    if end > data.len() {
        return Err(HostError::InvalidArgument);
    }
    Ok(u64::from_le_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
        data[off + 4],
        data[off + 5],
        data[off + 6],
        data[off + 7],
    ]))
}

fn read_cstr<'a>(data: &'a [u8], start: usize, limit: usize) -> Result<&'a str, HostError> {
    if start >= limit || limit > data.len() {
        return Err(HostError::InvalidArgument);
    }
    let slice = &data[start..limit];
    let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    core::str::from_utf8(&slice[..nul]).map_err(|_| HostError::InvalidArgument)
}

pub fn is_macho64_magic(image: &[u8]) -> bool {
    if image.len() < 4 {
        return false;
    }
    u32::from_le_bytes([image[0], image[1], image[2], image[3]]) == MH_MAGIC_64
}

pub fn parse_macho64<'a>(image: &'a [u8]) -> Result<BinaryImage<'a>, HostError> {
    parse_macho64_with_bias(image, 0, false)
}

pub fn parse_macho64_with_bias<'a>(
    image: &'a [u8],
    load_bias: u64,
    expect_dylib: bool,
) -> Result<BinaryImage<'a>, HostError> {
    if image.len() < size_of::<MachHeader64>() {
        return Err(HostError::InvalidArgument);
    }
    let hdr: MachHeader64 = read_struct(image, 0)?;
    let expected_type = if expect_dylib { MH_DYLIB } else { MH_EXECUTE };
    if hdr.magic != MH_MAGIC_64 || hdr.cputype != CPU_TYPE_X86_64 || hdr.filetype != expected_type {
        return Err(HostError::InvalidArgument);
    }

    let cmds_start = size_of::<MachHeader64>();
    let cmds_end = cmds_start
        .checked_add(hdr.sizeofcmds as usize)
        .ok_or(HostError::InvalidArgument)?;
    if cmds_end > image.len() {
        return Err(HostError::InvalidArgument);
    }

    let mut segments: [Option<LoadSegment<'a>>; MAX_LOAD_SEGMENTS] = [None; MAX_LOAD_SEGMENTS];
    let mut segment_count = 0usize;
    let mut dylib_paths: [Option<&'a str>; MAX_LOAD_DYLIBS] = [None; MAX_LOAD_DYLIBS];
    let mut dylib_count = 0usize;
    let mut got_sections: [Option<GotSection>; MAX_GOT_SECTIONS] = [None; MAX_GOT_SECTIONS];
    let mut got_count = 0usize;
    let mut raw_symtab: Option<(u32, u32, u32, u32)> = None;
    let mut raw_indirect: (u32, u32) = (0, 0);

    let mut text_vmaddr: Option<u64> = None;
    let mut entry_ip: Option<u64> = None;
    let mut main_entryoff: Option<u64> = None;

    let mut cursor = cmds_start;
    for _ in 0..hdr.ncmds {
        if cursor + size_of::<LoadCommand>() > cmds_end {
            return Err(HostError::InvalidArgument);
        }
        let lc: LoadCommand = read_struct(image, cursor)?;
        let cmdsize = lc.cmdsize as usize;
        if cmdsize < size_of::<LoadCommand>() || cursor + cmdsize > cmds_end {
            return Err(HostError::InvalidArgument);
        }

        match lc.cmd {
            LC_SEGMENT_64 => {
                if cmdsize < size_of::<SegmentCommand64>() {
                    return Err(HostError::InvalidArgument);
                }
                let seg: SegmentCommand64 = read_struct(image, cursor)?;
                let sects_bytes = (seg.nsects as usize)
                    .checked_mul(size_of::<Section64>())
                    .ok_or(HostError::InvalidArgument)?;
                let min_cmd = size_of::<SegmentCommand64>()
                    .checked_add(sects_bytes)
                    .ok_or(HostError::InvalidArgument)?;
                if cmdsize < min_cmd {
                    return Err(HostError::InvalidArgument);
                }

                // Skip __PAGEZERO or empty unmapped guard segments.
                if seg.vmsize == 0 || (seg.initprot == 0 && seg.filesize == 0) {
                    cursor += cmdsize;
                    continue;
                }
                // Enforce W^X strictly.
                let write = (seg.initprot & VM_PROT_WRITE) != 0;
                let exec = (seg.initprot & VM_PROT_EXECUTE) != 0;
                let read = (seg.initprot & VM_PROT_READ) != 0;
                if write && exec {
                    return Err(HostError::PermissionDenied);
                }

                let eff_bias = if seg.vmaddr < MACHO_DIRECT_BASE_MIN {
                    load_bias
                } else {
                    0
                };
                let seg_vaddr = seg
                    .vmaddr
                    .checked_add(eff_bias)
                    .ok_or(HostError::BadAddress)?;
                let vm_end = seg_vaddr
                    .checked_add(seg.vmsize)
                    .ok_or(HostError::InvalidArgument)?;
                if seg_vaddr == 0 || vm_end > USER_ADDR_MAX {
                    return Err(HostError::BadAddress);
                }
                if seg.filesize > seg.vmsize {
                    return Err(HostError::InvalidArgument);
                }
                let f_start =
                    usize::try_from(seg.fileoff).map_err(|_| HostError::InvalidArgument)?;
                let f_len =
                    usize::try_from(seg.filesize).map_err(|_| HostError::InvalidArgument)?;
                let f_end = f_start
                    .checked_add(f_len)
                    .ok_or(HostError::InvalidArgument)?;
                if f_end > image.len() {
                    return Err(HostError::InvalidArgument);
                }

                if &seg.segname[..6] == b"__TEXT" && text_vmaddr.is_none() {
                    text_vmaddr = Some(seg_vaddr);
                }

                for s_idx in 0..(seg.nsects as usize) {
                    let sec_off =
                        cursor + size_of::<SegmentCommand64>() + s_idx * size_of::<Section64>();
                    let sec: Section64 = read_struct(image, sec_off)?;
                    if (sec.flags & SECTION_TYPE) == S_NON_LAZY_SYMBOL_POINTERS && sec.size > 0 {
                        if !write || (sec.size & 7) != 0 {
                            return Err(HostError::InvalidArgument);
                        }
                        let got_va = sec
                            .addr
                            .checked_add(eff_bias)
                            .ok_or(HostError::BadAddress)?;
                        let got_end = got_va
                            .checked_add(sec.size)
                            .ok_or(HostError::BadAddress)?;
                        if got_va < seg_vaddr || got_end > vm_end {
                            return Err(HostError::BadAddress);
                        }
                        if got_count >= MAX_GOT_SECTIONS {
                            return Err(HostError::OutOfMemory);
                        }
                        got_sections[got_count] = Some(GotSection {
                            vaddr: got_va,
                            size: sec.size,
                            indirect_index: sec.reserved1,
                        });
                        got_count += 1;
                    }
                }

                if segment_count >= MAX_LOAD_SEGMENTS {
                    return Err(HostError::OutOfMemory);
                }
                segments[segment_count] = Some(LoadSegment {
                    vaddr: seg_vaddr,
                    mem_size: seg.vmsize,
                    file_data: &image[f_start..f_end],
                    perms: MapPerms { read, write, exec },
                });
                segment_count += 1;
            }
            LC_LOAD_DYLIB => {
                if cmdsize < size_of::<DylibCommand>() {
                    return Err(HostError::InvalidArgument);
                }
                let dc: DylibCommand = read_struct(image, cursor)?;
                let name_off = dc.name_offset as usize;
                if name_off < size_of::<DylibCommand>() || name_off >= cmdsize {
                    return Err(HostError::InvalidArgument);
                }
                let path = read_cstr(image, cursor + name_off, cursor + cmdsize)?;
                if path.is_empty() {
                    return Err(HostError::InvalidArgument);
                }
                if dylib_count >= MAX_LOAD_DYLIBS {
                    return Err(HostError::OutOfMemory);
                }
                dylib_paths[dylib_count] = Some(path);
                dylib_count += 1;
            }
            LC_SYMTAB => {
                if cmdsize < size_of::<SymtabCommand>() {
                    return Err(HostError::InvalidArgument);
                }
                let sc: SymtabCommand = read_struct(image, cursor)?;
                let sym_bytes = (sc.nsyms as usize)
                    .checked_mul(size_of::<Nlist64>())
                    .ok_or(HostError::InvalidArgument)?;
                let sym_end = (sc.symoff as usize)
                    .checked_add(sym_bytes)
                    .ok_or(HostError::InvalidArgument)?;
                let str_end = (sc.stroff as usize)
                    .checked_add(sc.strsize as usize)
                    .ok_or(HostError::InvalidArgument)?;
                if sym_end > image.len() || str_end > image.len() {
                    return Err(HostError::InvalidArgument);
                }
                raw_symtab = Some((sc.symoff, sc.nsyms, sc.stroff, sc.strsize));
            }
            LC_DYSYMTAB => {
                if cmdsize < size_of::<DysymtabCommand>() {
                    return Err(HostError::InvalidArgument);
                }
                let dsc: DysymtabCommand = read_struct(image, cursor)?;
                let ind_bytes = (dsc.nindirectsyms as usize)
                    .checked_mul(4)
                    .ok_or(HostError::InvalidArgument)?;
                let ind_end = (dsc.indirectsymoff as usize)
                    .checked_add(ind_bytes)
                    .ok_or(HostError::InvalidArgument)?;
                if ind_end > image.len() {
                    return Err(HostError::InvalidArgument);
                }
                raw_indirect = (dsc.indirectsymoff, dsc.nindirectsyms);
            }
            LC_UNIXTHREAD => {
                if cmdsize < 16 + X86_THREAD_STATE64_MIN_BYTES {
                    return Err(HostError::InvalidArgument);
                }
                let flavor = read_le_u32(image, cursor + 8)?;
                if flavor != X86_THREAD_STATE64 {
                    return Err(HostError::NotSupported);
                }
                let rip = read_le_u64(image, cursor + 16 + X86_THREAD_STATE64_RIP_OFFSET)?;
                if rip == 0 || rip >= USER_ADDR_MAX {
                    return Err(HostError::BadAddress);
                }
                entry_ip = Some(rip);
            }
            LC_MAIN => {
                if cmdsize < size_of::<EntryPointCommand>() {
                    return Err(HostError::InvalidArgument);
                }
                let ep: EntryPointCommand = read_struct(image, cursor)?;
                main_entryoff = Some(ep.entryoff);
            }
            LC_ID_DYLIB => {}
            _ => {}
        }

        cursor += cmdsize;
    }

    if segment_count == 0 {
        return Err(HostError::InvalidArgument);
    }

    let final_entry = if expect_dylib {
        0
    } else {
        let ip = match (entry_ip, main_entryoff, text_vmaddr) {
            (Some(ip), _, _) => ip,
            (None, Some(off), Some(base)) => base.checked_add(off).ok_or(HostError::BadAddress)?,
            _ => return Err(HostError::InvalidArgument),
        };
        if ip == 0 || ip >= USER_ADDR_MAX {
            return Err(HostError::InvalidArgument);
        }
        ip
    };

    let symtab = raw_symtab.map(|(symoff, nsyms, stroff, strsize)| SymtabRegion {
        symoff,
        nsyms,
        stroff,
        strsize,
        indirectsymoff: raw_indirect.0,
        nindirectsyms: raw_indirect.1,
    });

    Ok(BinaryImage {
        entry_ip: final_entry,
        load_bias,
        is_dylib: expect_dylib,
        segments,
        segment_count,
        dylib_paths,
        dylib_count,
        got_sections,
        got_count,
        symtab,
    })
}

fn sym_names_match(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if let Some(stripped) = a.strip_prefix('_') {
        if stripped == b {
            return true;
        }
    }
    if let Some(stripped) = b.strip_prefix('_') {
        if stripped == a {
            return true;
        }
    }
    false
}

pub fn resolve_dylib_symbol(
    dylib_parsed: &BinaryImage<'_>,
    dylib_bytes: &[u8],
    symbol_name: &str,
) -> Result<u64, HostError> {
    let st = dylib_parsed.symtab.ok_or(HostError::NotFound)?;
    let str_base = st.stroff as usize;
    let str_limit = str_base
        .checked_add(st.strsize as usize)
        .ok_or(HostError::InvalidArgument)?;

    for i in 0..(st.nsyms as usize) {
        let nl_off = (st.symoff as usize)
            .checked_add(i * size_of::<Nlist64>())
            .ok_or(HostError::InvalidArgument)?;
        let nl: Nlist64 = read_struct(dylib_bytes, nl_off)?;
        if (nl.n_type & N_STAB) != 0
            || (nl.n_type & N_TYPE) != N_SECT
            || (nl.n_type & N_EXT) == 0
            || nl.n_value == 0
            || nl.n_strx == 0
        {
            continue;
        }
        let name_start = str_base
            .checked_add(nl.n_strx as usize)
            .ok_or(HostError::InvalidArgument)?;
        let cand = read_cstr(dylib_bytes, name_start, str_limit)?;
        if sym_names_match(cand, symbol_name) {
            let addr = if nl.n_value < MACHO_DIRECT_BASE_MIN {
                dylib_parsed
                    .load_bias
                    .checked_add(nl.n_value)
                    .ok_or(HostError::BadAddress)?
            } else {
                nl.n_value
            };
            if addr == 0 || addr >= USER_ADDR_MAX {
                return Err(HostError::BadAddress);
            }
            return Ok(addr);
        }
    }

    Err(HostError::NotFound)
}

pub fn bind_non_lazy_pointers<R, W>(
    exe_parsed: &BinaryImage<'_>,
    exe_bytes: &[u8],
    mut resolve_sym: R,
    mut write_u64: W,
) -> Result<usize, HostError>
where
    R: FnMut(&str) -> Result<u64, HostError>,
    W: FnMut(u64, u64) -> Result<(), HostError>,
{
    if exe_parsed.got_count == 0 {
        return Ok(0);
    }
    let st = exe_parsed.symtab.ok_or(HostError::InvalidArgument)?;
    let str_base = st.stroff as usize;
    let str_limit = str_base
        .checked_add(st.strsize as usize)
        .ok_or(HostError::InvalidArgument)?;

    let mut bound = 0usize;
    for g in exe_parsed.got_sections[..exe_parsed.got_count]
        .iter()
        .flatten()
    {
        let slots = (g.size / 8) as usize;
        for k in 0..slots {
            let ind_idx = (g.indirect_index as usize)
                .checked_add(k)
                .ok_or(HostError::InvalidArgument)?;
            if ind_idx >= st.nindirectsyms as usize {
                return Err(HostError::InvalidArgument);
            }
            let ind_off = (st.indirectsymoff as usize)
                .checked_add(ind_idx * 4)
                .ok_or(HostError::InvalidArgument)?;
            let sym_idx = read_le_u32(exe_bytes, ind_off)? as usize;
            if sym_idx >= st.nsyms as usize {
                return Err(HostError::InvalidArgument);
            }
            let nl_off = (st.symoff as usize)
                .checked_add(sym_idx * size_of::<Nlist64>())
                .ok_or(HostError::InvalidArgument)?;
            let nl: Nlist64 = read_struct(exe_bytes, nl_off)?;
            let name_start = str_base
                .checked_add(nl.n_strx as usize)
                .ok_or(HostError::InvalidArgument)?;
            let sym_name = read_cstr(exe_bytes, name_start, str_limit)?;
            let resolved_addr = resolve_sym(sym_name)?;
            let slot_va = g
                .vaddr
                .checked_add((k as u64) * 8)
                .ok_or(HostError::BadAddress)?;
            write_u64(slot_va, resolved_addr)?;
            bound += 1;
        }
    }

    Ok(bound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_macho(initprot: u32) -> [u8; 4096] {
        let mut buf = [0u8; 4096];
        let hdr = MachHeader64 {
            magic: MH_MAGIC_64,
            cputype: CPU_TYPE_X86_64,
            cpusubtype: 3,
            filetype: MH_EXECUTE,
            ncmds: 2,
            sizeofcmds: (size_of::<SegmentCommand64>() + size_of::<EntryPointCommand>()) as u32,
            flags: 0,
            reserved: 0,
        };
        let mut segname = [0u8; 16];
        segname[..6].copy_from_slice(b"__TEXT");
        let seg = SegmentCommand64 {
            cmd: LC_SEGMENT_64,
            cmdsize: size_of::<SegmentCommand64>() as u32,
            segname,
            vmaddr: 0x0001_0000_0000,
            vmsize: 0x1000,
            fileoff: 0,
            filesize: 0x1000,
            maxprot: 7,
            initprot,
            nsects: 0,
            flags: 0,
        };
        let ep = EntryPointCommand {
            cmd: LC_MAIN,
            cmdsize: size_of::<EntryPointCommand>() as u32,
            entryoff: 0x200,
            stacksize: 0,
        };
        // SAFETY: Test buffer is 4096 bytes and structures fit cleanly at offsets 0, 32, 104.
        unsafe {
            ptr::write_unaligned(buf.as_mut_ptr() as *mut MachHeader64, hdr);
            ptr::write_unaligned(buf.as_mut_ptr().add(32) as *mut SegmentCommand64, seg);
            ptr::write_unaligned(buf.as_mut_ptr().add(104) as *mut EntryPointCommand, ep);
        }
        buf
    }

    #[test]
    fn parses_valid_macho64_with_lc_main() {
        let img = build_minimal_macho(VM_PROT_READ | VM_PROT_EXECUTE);
        assert!(is_macho64_magic(&img));
        let parsed = parse_macho64(&img).expect("valid Mach-O 64-bit");
        assert_eq!(parsed.segment_count, 1);
        assert_eq!(parsed.entry_ip, 0x0001_0000_0200);
    }

    #[test]
    fn rejects_wx_segment() {
        let img = build_minimal_macho(VM_PROT_READ | VM_PROT_WRITE | VM_PROT_EXECUTE);
        assert_eq!(parse_macho64(&img).err(), Some(HostError::PermissionDenied));
    }

    #[test]
    fn parses_mh_dylib_and_resolves_exported_nlist64_symbol() {
        let mut buf = [0u8; 4096];
        let hdr = MachHeader64 {
            magic: MH_MAGIC_64,
            cputype: CPU_TYPE_X86_64,
            cpusubtype: 3,
            filetype: MH_DYLIB,
            ncmds: 2,
            sizeofcmds: (size_of::<SegmentCommand64>() + size_of::<SymtabCommand>()) as u32,
            flags: 0,
            reserved: 0,
        };
        let mut segname = [0u8; 16];
        segname[..6].copy_from_slice(b"__TEXT");
        let seg = SegmentCommand64 {
            cmd: LC_SEGMENT_64,
            cmdsize: size_of::<SegmentCommand64>() as u32,
            segname,
            vmaddr: 0,
            vmsize: 0x1000,
            fileoff: 0,
            filesize: 0x1000,
            maxprot: 5,
            initprot: VM_PROT_READ | VM_PROT_EXECUTE,
            nsects: 0,
            flags: 0,
        };
        let st = SymtabCommand {
            cmd: LC_SYMTAB,
            cmdsize: size_of::<SymtabCommand>() as u32,
            symoff: 512,
            nsyms: 1,
            stroff: 560,
            strsize: 32,
        };
        let nl = Nlist64 {
            n_strx: 1,
            n_type: N_SECT | N_EXT,
            n_sect: 1,
            n_desc: 0,
            n_value: 0x420,
        };
        // SAFETY: Offsets 0, 32, 104, 512 fit inside 4096-byte test buffer.
        unsafe {
            ptr::write_unaligned(buf.as_mut_ptr() as *mut MachHeader64, hdr);
            ptr::write_unaligned(buf.as_mut_ptr().add(32) as *mut SegmentCommand64, seg);
            ptr::write_unaligned(buf.as_mut_ptr().add(104) as *mut SymtabCommand, st);
            ptr::write_unaligned(buf.as_mut_ptr().add(512) as *mut Nlist64, nl);
        }
        buf[561..582].copy_from_slice(b"_roket_dylib_compute\0");

        let dparsed = parse_macho64_with_bias(&buf, 0x0001_2000_0000, true).expect("valid dylib");
        assert!(dparsed.is_dylib);
        let addr =
            resolve_dylib_symbol(&dparsed, &buf, "roket_dylib_compute").expect("symbol found");
        assert_eq!(addr, 0x0001_2000_0420);
    }
}
