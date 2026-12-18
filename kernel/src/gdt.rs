//! The Global Descriptor Table and Task State Segment.
//!
//! On x86_64 these mostly matter for two things: telling the CPU which code
//! is kernel (ring 0) and which is user (ring 3), and giving it known-good
//! stacks to switch to when something goes badly wrong, such as a kernel
//! stack overflow.

use core::arch::asm;
use core::mem::size_of;

pub const KERNEL_CODE: u16 = 0x08;
pub const KERNEL_DATA: u16 = 0x10;
pub const USER_DATA: u16 = 0x18 | 3;
pub const USER_CODE: u16 = 0x20 | 3;
const TSS_SELECTOR: u16 = 0x28;

/// Interrupt Stack Table slot used for double faults (1-based in the IDT).
pub const DOUBLE_FAULT_IST: u8 = 1;

#[repr(C, packed)]
struct TaskStateSegment {
    _reserved0: u32,
    /// Stacks used when an interrupt arrives from user mode (ring 3 to 0).
    rsp: [u64; 3],
    _reserved1: u64,
    /// Dedicated emergency stacks, selected per interrupt vector.
    ist: [u64; 7],
    _reserved2: u64,
    _reserved3: u16,
    iomap_base: u16,
}

static mut TSS: TaskStateSegment = TaskStateSegment {
    _reserved0: 0,
    rsp: [0; 3],
    _reserved1: 0,
    ist: [0; 7],
    _reserved2: 0,
    _reserved3: 0,
    // No I/O permission bitmap: user programs may never touch I/O ports.
    iomap_base: size_of::<TaskStateSegment>() as u16,
};

static mut GDT: [u64; 7] = [
    0,                     // Null descriptor.
    0x00AF_9A00_0000_FFFF, // Kernel code: 64-bit, ring 0.
    0x00CF_9200_0000_FFFF, // Kernel data: ring 0.
    0x00CF_F200_0000_FFFF, // User data: ring 3.
    0x00AF_FA00_0000_FFFF, // User code: 64-bit, ring 3.
    0,                     // TSS, low half (filled in at runtime).
    0,                     // TSS, high half.
];

#[repr(C, packed)]
struct DescriptorPointer {
    limit: u16,
    base: u64,
}

/// Loads the GDT and TSS. `double_fault_stack_top` is the top of a stack
/// that is only ever used to report double faults.
pub fn init(double_fault_stack_top: u64) {
    // SAFETY: called once on the boot CPU before anything else uses the
    // GDT or TSS, so nothing else can be reading these statics.
    unsafe {
        let tss = &raw mut TSS;
        (*tss).ist[(DOUBLE_FAULT_IST - 1) as usize] = double_fault_stack_top;

        let base = tss as u64;
        let limit = (size_of::<TaskStateSegment>() - 1) as u64;
        let gdt = &raw mut GDT;
        // 64-bit available TSS descriptor (type 0x9), present.
        (*gdt)[5] = (limit & 0xFFFF)
            | ((base & 0xFF_FFFF) << 16)
            | (0x89 << 40)
            | (((limit >> 16) & 0xF) << 48)
            | (((base >> 24) & 0xFF) << 56);
        (*gdt)[6] = base >> 32;

        let pointer = DescriptorPointer {
            limit: (size_of::<[u64; 7]>() - 1) as u16,
            base: gdt as u64,
        };
        asm!(
            "lgdt [{ptr}]",
            // Reload CS with a far return, then the data segments.
            "push {code}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            "retfq",
            "2:",
            "mov ds, {data:x}",
            "mov es, {data:x}",
            "mov ss, {data:x}",
            "xor {tmp:e}, {tmp:e}",
            "mov fs, {tmp:x}",
            "mov gs, {tmp:x}",
            "ltr {tss:x}",
            ptr = in(reg) &raw const pointer,
            code = in(reg) KERNEL_CODE as u64,
            data = in(reg) KERNEL_DATA as u64,
            tss = in(reg) TSS_SELECTOR as u64,
            tmp = out(reg) _,
        );
    }
}

/// Moves the double-fault handler to a new emergency stack.
pub fn set_double_fault_stack(top: u64) {
    // SAFETY: the CPU only reads the IST entry when a double fault happens,
    // and this runs with interrupts disabled.
    unsafe {
        let tss = &raw mut TSS;
        (*tss).ist[(DOUBLE_FAULT_IST - 1) as usize] = top;
    }
}

/// Sets the stack the CPU switches to when a user program traps into the
/// kernel (an exception, or later a hardware interrupt).
pub fn set_kernel_entry_stack(top: u64) {
    // SAFETY: as for `set_double_fault_stack`.
    unsafe {
        let tss = &raw mut TSS;
        (*tss).rsp[0] = top;
    }
}
