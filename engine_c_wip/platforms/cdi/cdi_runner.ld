/* CD-i Unicorn runner linker script — same 0x8000 load address as cdi.ld,
   but a 4 MB RAM window so the 2 MB bump arena + streamed blobs can live in
   flat memory for the smoke test. The production 1 MB map is cdi.ld. */
OUTPUT_FORMAT("elf32-m68k")
ENTRY(_start)

MEMORY {
    ram (rwx) : ORIGIN = 0x00008000, LENGTH = 0x003F8000   /* 4 MB - 32 KB */
}

SECTIONS {
    .text : {
        *(.text .text.*)
        *(.rodata .rodata.*)
        *(.got .got.*)
    } > ram

    .data : {
        *(.data .data.*)
        *(.sdata .sdata.*)
        _sidata = LOADADDR(.data);
        _sdata = .;
    } > ram

    .bss (NOLOAD) : {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        __bss_end = .;
    } > ram

    . = ALIGN(8);
    __stack = ORIGIN(ram) + LENGTH(ram);
}
