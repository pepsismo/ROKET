#!/usr/bin/env python3
"""Converts an x86_64 ELF image into a Mach-O 64-bit MH_EXECUTE or MH_DYLIB."""
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
CPU_TYPE_X86_64 = 0x01000007
CPU_SUBTYPE_X86_64_ALL = 3
MH_EXECUTE = 2
MH_DYLIB = 6

LC_SYMTAB = 0x02
LC_DYSYMTAB = 0x0B
LC_LOAD_DYLIB = 0x0C
LC_ID_DYLIB = 0x0D
LC_SEGMENT_64 = 0x19
LC_MAIN = 0x80000028

S_NON_LAZY_SYMBOL_POINTERS = 0x06
N_EXT = 0x01
N_SECT = 0x0E

VM_PROT_READ = 1
VM_PROT_WRITE = 2
VM_PROT_EXECUTE = 4

PT_LOAD = 1
SHT_SYMTAB = 2
STB_GLOBAL = 1
PF_X = 1
PF_W = 2
PF_R = 4
PAGE_SIZE = 0x1000


def align_up(v: int, a: int) -> int:
    return (v + a - 1) & ~(a - 1)


def read_elf_symbols(elf: bytes):
    (
        _e_entry,
        _e_phoff,
        e_shoff,
        _flags,
        _ehsize,
        _phentsize,
        _phnum,
        e_shentsize,
        e_shnum,
        _shstrndx,
    ) = struct.unpack_from("<QQQIHHHHHH", elf, 24)
    if e_shoff == 0 or e_shnum == 0:
        return []

    shdrs = []
    for i in range(e_shnum):
        shdrs.append(struct.unpack_from("<IIQQQQIIQQ", elf, e_shoff + i * e_shentsize))

    syms = []
    for sh in shdrs:
        sh_type = sh[1]
        if sh_type == SHT_SYMTAB:
            sym_off, sym_sz, str_idx, entsz = sh[4], sh[5], sh[6], sh[9] or 24
            str_off, str_sz = shdrs[str_idx][4], shdrs[str_idx][5]
            strtab = elf[str_off : str_off + str_sz]
            for off in range(0, sym_sz, entsz):
                st_name, st_info, _other, st_shndx, st_value, _st_sz = struct.unpack_from(
                    "<IBBHQQ", elf, sym_off + off
                )
                if st_name == 0 or st_name >= len(strtab):
                    continue
                end = strtab.find(b"\x00", st_name)
                name = strtab[st_name : (end if end != -1 else len(strtab))].decode("utf-8")
                syms.append((name, st_info, st_shndx, st_value))
    return syms


def pack_dylib_cmd(cmd: int, path: str) -> bytes:
    raw = path.encode("utf-8") + b"\x00"
    cmdsize = align_up(24 + len(raw), 8)
    return struct.pack("<IIIIII", cmd, cmdsize, 24, 2, 0x00010000, 0x00010000) + raw.ljust(
        cmdsize - 24, b"\x00"
    )


def main() -> None:
    args = sys.argv[1:]
    is_dylib = False
    dylib_id = None
    load_dylibs = []

    pos = []
    i = 0
    while i < len(args):
        if args[i] == "--dylib":
            is_dylib = True
            dylib_id = args[i + 1]
            i += 2
        elif args[i] == "--load-dylib":
            load_dylibs.append(args[i + 1])
            i += 2
        else:
            pos.append(args[i])
            i += 1

    if len(pos) != 2:
        sys.exit(f"Usage: {sys.argv[0]} [--dylib <id>] [--load-dylib <path>] <in.elf> <out.macho>")

    with open(pos[0], "rb") as f:
        elf = f.read()

    if elf[:4] != b"\x7fELF" or elf[4] != 2 or elf[5] != 1:
        sys.exit("Expected 64-bit little-endian ELF")

    e_entry, e_phoff, _shoff, _flags, _ehsize, e_phentsize, e_phnum, *_ = struct.unpack_from(
        "<QQQIHHHHHH", elf, 24
    )

    loads = []
    for idx in range(e_phnum):
        off = e_phoff + idx * e_phentsize
        p_type, p_flags, p_offset, p_vaddr, _paddr, p_filesz, p_memsz, _align = struct.unpack_from(
            "<IIQQQQQQ", elf, off
        )
        if p_type == PT_LOAD and p_memsz > 0:
            page_va = p_vaddr & ~(PAGE_SIZE - 1)
            pad = p_vaddr - page_va
            blob = b"\x00" * pad + elf[p_offset : p_offset + p_filesz]
            vmsize = align_up(pad + p_memsz, PAGE_SIZE)
            loads.append((page_va, vmsize, blob, p_flags))

    if not loads:
        sys.exit("No PT_LOAD segments found")

    elf_syms = read_elf_symbols(elf)
    got_syms = sorted(
        [(val, name[len("__got_") :]) for (name, _info, shndx, val) in elf_syms if shndx != 0 and name.startswith("__got_")],
        key=lambda x: x[0],
    )

    header_va = 0x0001_2000_0000 if is_dylib else 0x0001_0000_0000
    file_blobs = []
    seg_cmds = []

    first_va, first_vmsz, first_blob, first_flags = loads[0]
    if first_flags & PF_W:
        sys.exit("First PT_LOAD must not be writable")
    if first_va == header_va:
        code_part = first_blob[PAGE_SIZE:]
        text_file_len = PAGE_SIZE + align_up(len(code_part), PAGE_SIZE)
        text_vmsz = first_vmsz
        first_blob = code_part
    elif first_va == header_va + PAGE_SIZE:
        text_file_len = PAGE_SIZE + align_up(len(first_blob), PAGE_SIZE)
        text_vmsz = PAGE_SIZE + first_vmsz
    else:
        sys.exit(f"Expected first RX PT_LOAD at {header_va:#x}, got {first_va:#x}")

    seg_cmds.append(
        struct.pack(
            "<II16sQQQQIIII",
            LC_SEGMENT_64,
            72,
            b"__TEXT".ljust(16, b"\x00"),
            header_va,
            text_vmsz,
            0,
            text_file_len,
            VM_PROT_READ | VM_PROT_EXECUTE,
            VM_PROT_READ | VM_PROT_EXECUTE,
            0,
            0,
        )
    )
    cur_file_off = text_file_len
    file_blobs.append((PAGE_SIZE, first_blob))

    for idx, (va, vmsz, blob, flags) in enumerate(loads[1:], start=1):
        prot = 0
        if flags & PF_R:
            prot |= VM_PROT_READ
        if flags & PF_W:
            prot |= VM_PROT_WRITE
        if flags & PF_X:
            prot |= VM_PROT_EXECUTE
        name = b"__DATA" if (flags & PF_W) else f"__SEG{idx}".encode()
        flen = align_up(len(blob), PAGE_SIZE) if len(blob) > 0 else 0

        sect_blob = b""
        nsects = 0
        if (flags & PF_W) and got_syms and not is_dylib:
            got_base = got_syms[0][0]
            got_size = 8 * len(got_syms)
            for k, (gva, _gname) in enumerate(got_syms):
                if gva != got_base + k * 8:
                    sys.exit("__got_* pointers must be contiguous in .macho_got")
            nsects = 1
            sect_blob = struct.pack(
                "<16s16sQQIIIIIIII",
                b"__got".ljust(16, b"\x00"),
                b"__DATA".ljust(16, b"\x00"),
                got_base,
                got_size,
                cur_file_off + (got_base - va),
                3,
                0,
                0,
                S_NON_LAZY_SYMBOL_POINTERS,
                0,
                0,
                0,
            )

        seg_cmds.append(
            struct.pack(
                "<II16sQQQQIIII",
                LC_SEGMENT_64,
                72 + len(sect_blob),
                name.ljust(16, b"\x00"),
                va,
                vmsz,
                cur_file_off,
                flen,
                prot,
                prot,
                nsects,
                0,
            )
            + sect_blob
        )
        if flen > 0:
            file_blobs.append((cur_file_off, blob))
            cur_file_off += flen

    extra_cmds = []
    if is_dylib:
        extra_cmds.append(pack_dylib_cmd(LC_ID_DYLIB, dylib_id))
        strtab = bytearray(b"\x00")
        nlists = bytearray()
        nsyms = 0
        for name, st_info, st_shndx, st_val in elf_syms:
            bind = st_info >> 4
            if bind == STB_GLOBAL and st_shndx != 0 and st_val >= header_va and not name.startswith("_"):
                strx = len(strtab)
                strtab.extend(("_" + name).encode("utf-8") + b"\x00")
                nlists.extend(struct.pack("<IBBHQ", strx, N_SECT | N_EXT, 1, 0, st_val))
                nsyms += 1
        symoff = cur_file_off
        file_blobs.append((symoff, bytes(nlists)))
        cur_file_off += len(nlists)
        stroff = cur_file_off
        file_blobs.append((stroff, bytes(strtab)))
        cur_file_off += align_up(len(strtab), 8)
        extra_cmds.append(
            struct.pack("<IIIIII", LC_SYMTAB, 24, symoff, nsyms, stroff, len(strtab))
        )
    else:
        for dpath in load_dylibs:
            extra_cmds.append(pack_dylib_cmd(LC_LOAD_DYLIB, dpath))
        if got_syms:
            strtab = bytearray(b"\x00")
            nlists = bytearray()
            indirect = bytearray()
            for idx, (_gva, target_name) in enumerate(got_syms):
                strx = len(strtab)
                strtab.extend(("_" + target_name).encode("utf-8") + b"\x00")
                nlists.extend(struct.pack("<IBBHQ", strx, N_EXT, 0, 0x0100, 0))
                indirect.extend(struct.pack("<I", idx))
            symoff = cur_file_off
            file_blobs.append((symoff, bytes(nlists)))
            cur_file_off += len(nlists)
            indoff = cur_file_off
            file_blobs.append((indoff, bytes(indirect)))
            cur_file_off += len(indirect)
            stroff = cur_file_off
            file_blobs.append((stroff, bytes(strtab)))
            cur_file_off += align_up(len(strtab), 8)
            nsyms = len(got_syms)
            extra_cmds.append(
                struct.pack("<IIIIII", LC_SYMTAB, 24, symoff, nsyms, stroff, len(strtab))
            )
            extra_cmds.append(
                struct.pack(
                    "<20I",
                    LC_DYSYMTAB,
                    80,
                    0,
                    0,
                    0,
                    0,
                    0,
                    nsyms,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    indoff,
                    nsyms,
                    0,
                    0,
                    0,
                    0,
                )
            )
        entryoff = e_entry - header_va
        extra_cmds.append(struct.pack("<IIQQ", LC_MAIN, 24, entryoff, 0))

    cmds = b"".join(seg_cmds) + b"".join(extra_cmds)
    ncmds = len(seg_cmds) + len(extra_cmds)

    hdr = struct.pack(
        "<IIIIIIII",
        MH_MAGIC_64,
        CPU_TYPE_X86_64,
        CPU_SUBTYPE_X86_64_ALL,
        MH_DYLIB if is_dylib else MH_EXECUTE,
        ncmds,
        len(cmds),
        0,
        0,
    )
    if len(hdr) + len(cmds) > PAGE_SIZE:
        sys.exit("Mach-O headers exceed page 0")

    out = bytearray(cur_file_off)
    out[0 : len(hdr)] = hdr
    out[len(hdr) : len(hdr) + len(cmds)] = cmds
    for foff, blob in file_blobs:
        out[foff : foff + len(blob)] = blob

    with open(pos[1], "wb") as f:
        f.write(out)


if __name__ == "__main__":
    main()
