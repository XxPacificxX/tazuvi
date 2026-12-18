/* Layout for user programs. Like the kernel, every segment is page aligned
 * and either writable or executable, never both (the kernel refuses to load
 * a program that asks for both). */
OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)

PHDRS
{
    text   PT_LOAD FLAGS(5);  /* read + execute */
    rodata PT_LOAD FLAGS(4);  /* read only */
    data   PT_LOAD FLAGS(6);  /* read + write */
}

SECTIONS
{
    . = 0x400000;
    .text : { *(.text .text.*) } :text
    . = ALIGN(4096);
    .rodata : { *(.rodata .rodata.*) } :rodata
    . = ALIGN(4096);
    .data : { *(.data .data.*) } :data
    .bss : { *(.bss .bss.*) *(COMMON) } :data
    /DISCARD/ : { *(.eh_frame*) *(.note .note.*) *(.comment) }
}
