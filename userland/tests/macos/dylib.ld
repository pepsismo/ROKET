SECTIONS
{
    . = 0x120001000;
    .text : ALIGN(0x1000) {
        *(.text .text.*)
        *(.rodata .rodata.*)
    }

    . = ALIGN(0x1000);
    .data : ALIGN(0x1000) {
        *(.data .data.*)
    }

    .bss : {
        *(.bss .bss.* COMMON)
    }

    /DISCARD/ : {
        *(.note* .eh_frame* .comment*)
    }
}
