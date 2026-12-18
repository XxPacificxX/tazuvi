/* Kernel linker script.
 * Every section gets its own page-aligned segment with the smallest
 * permissions it needs: code is never writable and data is never executable
 * (W^X). Flags: 1 = execute, 2 = write, 4 = read. */
OUTPUT_FORMAT(elf64-x86-64)
ENTRY(kmain)

PHDRS
{
    limine_requests PT_LOAD FLAGS(6);  /* read + write */
    text            PT_LOAD FLAGS(5);  /* read + execute */
    rodata          PT_LOAD FLAGS(4);  /* read only */
    data            PT_LOAD FLAGS(6);  /* read + write */
}

SECTIONS
{
    /* The kernel lives in the top 2 GiB of the address space. */
    . = 0xffffffff80000000;

    __kernel_start = .;
    __requests_start = .;
    .limine_requests : {
        KEEP(*(.limine_requests_start))
        KEEP(*(.limine_requests))
        KEEP(*(.limine_requests_end))
    } :limine_requests

    . = ALIGN(CONSTANT(MAXPAGESIZE));
    __text_start = .;
    .text : { *(.text .text.*) } :text
    . = ALIGN(CONSTANT(MAXPAGESIZE));
    __text_end = .;

    __rodata_start = .;
    .rodata : { *(.rodata .rodata.*) } :rodata
    . = ALIGN(CONSTANT(MAXPAGESIZE));
    __rodata_end = .;

    __data_start = .;
    .data : { *(.data .data.*) } :data
    .bss : { *(.bss .bss.*) *(COMMON) } :data
    . = ALIGN(CONSTANT(MAXPAGESIZE));
    __kernel_end = .;

    /DISCARD/ : { *(.eh_frame*) *(.note .note.*) }
}
