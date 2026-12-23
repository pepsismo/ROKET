ENTRY(_start)

SECTIONS
{
    . = 0x100001000;
    .text : ALIGN(0x1000) {
        *(.text .text.*)
        *(.rodata .rodata.*)
    }

    . = ALIGN(0x1000);
    .data : ALIGN(0x1000) {
        KEEP(*(.macho_got))
        *(.data .data.*)
    }

    .bss : {
        *(.bss .bss.* COMMON)
    }

    /DISCARD/ : {
        *(.note* .eh_frame* .comment*)
    }
}
