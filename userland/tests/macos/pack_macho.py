#!/usr/bin/env python3
"""Packs a flat x86_64 machine-code blob into a valid Mach-O 64-bit MH_EXECUTE binary."""
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
CPU_TYPE_X86_64 = 0x01000007
CPU_SUBTYPE_X86_64_ALL = 3
MH_EXECUTE = 2

LC_SEGMENT_64 = 0x19
LC_MAIN = 0x80000028
VM_PROT_READ = 1
VM_PROT_EXECUTE = 4

TEXT_VMADDR = 0x0001_0000_0000
CODE_OFFSET = 0x1000
PAGE_SIZE = 0x1000


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(f"Usage: {sys.argv[0]} <code.bin> <out.macho>")

    with open(sys.argv[1], "rb") as f:
        code = f.read()

    if len(code) == 0 or len(code) > PAGE_SIZE:
        sys.exit(f"Code size {len(code)} out of range (1..={PAGE_SIZE})")

    total_size = CODE_OFFSET + PAGE_SIZE
    seg_cmd = struct.pack(
        "<II16sQQQQIIII",
        LC_SEGMENT_64,
        72,
        b"__TEXT".ljust(16, b"\x00"),
        TEXT_VMADDR,
        total_size,
        0,
        total_size,
        VM_PROT_READ | VM_PROT_EXECUTE,
        VM_PROT_READ | VM_PROT_EXECUTE,
        0,
        0,
    )
    main_cmd = struct.pack("<IIQQ", LC_MAIN, 24, CODE_OFFSET, 0)
    cmds = seg_cmd + main_cmd

    hdr = struct.pack(
        "<IIIIIIII",
        MH_MAGIC_64,
        CPU_TYPE_X86_64,
        CPU_SUBTYPE_X86_64_ALL,
        MH_EXECUTE,
        2,
        len(cmds),
        0,
        0,
    )

    out = bytearray(total_size)
    out[0 : len(hdr)] = hdr
    out[len(hdr) : len(hdr) + len(cmds)] = cmds
    out[CODE_OFFSET : CODE_OFFSET + len(code)] = code

    with open(sys.argv[2], "wb") as f:
        f.write(out)


if __name__ == "__main__":
    main()
