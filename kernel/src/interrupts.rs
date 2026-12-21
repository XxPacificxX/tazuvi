//! CPU exceptions: catching crashes and reporting them clearly.
//!
//! Each of the 32 CPU exception vectors gets a tiny assembly entry stub that
//! saves every register into a [`TrapFrame`] and calls [`exception_dispatch`].
//! Writing the entry path in assembly (instead of relying on a compiler
//! feature) gives us exact control of the saved state, which later lets the
//! kernel safely resume user programs and system calls the same way.

use core::arch::{asm, global_asm};
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::gdt::{DOUBLE_FAULT_IST, KERNEL_CODE};

/// All registers as saved by the entry stub, lowest address first.
#[repr(C)]
#[derive(Debug, Clone, Default)]
pub struct TrapFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub vector: u64,
    pub error_code: u64,
    // Pushed by the CPU itself.
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

global_asm!(
    r#"
.macro ISR_NOERR n
isr_\n:
    push 0
    push \n
    jmp isr_common
.endm
.macro ISR_ERR n
isr_\n:
    push \n
    jmp isr_common
.endm

.section .text
ISR_NOERR 0
ISR_NOERR 1
ISR_NOERR 2
ISR_NOERR 3
ISR_NOERR 4
ISR_NOERR 5
ISR_NOERR 6
ISR_NOERR 7
ISR_ERR   8
ISR_NOERR 9
ISR_ERR   10
ISR_ERR   11
ISR_ERR   12
ISR_ERR   13
ISR_ERR   14
ISR_NOERR 15
ISR_NOERR 16
ISR_ERR   17
ISR_NOERR 18
ISR_NOERR 19
ISR_NOERR 20
ISR_ERR   21
ISR_NOERR 22
ISR_NOERR 23
ISR_NOERR 24
ISR_NOERR 25
ISR_NOERR 26
ISR_NOERR 27
ISR_NOERR 28
ISR_ERR   29
ISR_ERR   30
ISR_NOERR 31
ISR_NOERR 32
ISR_NOERR 255

isr_common:
    push rax
    push rbx
    push rcx
    push rdx
    push rsi
    push rdi
    push rbp
    push r8
    push r9
    push r10
    push r11
    push r12
    push r13
    push r14
    push r15
    mov rdi, rsp
    cld
    call exception_dispatch
.global isr_return
isr_return:
    pop r15
    pop r14
    pop r13
    pop r12
    pop r11
    pop r10
    pop r9
    pop r8
    pop rbp
    pop rdi
    pop rsi
    pop rdx
    pop rcx
    pop rbx
    pop rax
    add rsp, 16
    iretq

.section .data
.balign 8
.global isr_table
isr_table:
    .quad isr_0, isr_1, isr_2, isr_3, isr_4, isr_5, isr_6, isr_7
    .quad isr_8, isr_9, isr_10, isr_11, isr_12, isr_13, isr_14, isr_15
    .quad isr_16, isr_17, isr_18, isr_19, isr_20, isr_21, isr_22, isr_23
    .quad isr_24, isr_25, isr_26, isr_27, isr_28, isr_29, isr_30, isr_31
.global isr_timer
.global isr_spurious
isr_timer:
    .quad isr_32
isr_spurious:
    .quad isr_255

.section .text
// Memory probes used by the self-tests. A fault on the marked instruction is
// recovered by the page fault handler instead of crashing the kernel.

// u64 probe_write_byte(u8* addr, u8 value): returns 0 if the write worked,
// 1 if it faulted.
.global probe_write_byte
.global probe_write_insn
.global probe_write_fixup
probe_write_byte:
    xor eax, eax
probe_write_insn:
    mov byte ptr [rdi], sil
    ret
probe_write_fixup:
    mov eax, 1
    ret

// u64 probe_exec(void* addr): calls addr, which must hold a `ret`.
// Returns 0 if the code ran, 1 if the CPU refused to execute it.
.global probe_exec
probe_exec:
    xor eax, eax
    call rdi
    ret
"#
);

unsafe extern "C" {
    static isr_table: [u64; 32];
    static isr_timer: u64;
    static isr_spurious: u64;
    static probe_write_insn: u8;
    static probe_write_fixup: u8;
    fn probe_write_byte(addr: *mut u8, value: u8) -> u64;
    fn probe_exec(addr: *const u8) -> u64;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    flags: u8,
    offset_mid: u16,
    offset_high: u32,
    _zero: u32,
}

impl IdtEntry {
    const MISSING: Self = Self {
        offset_low: 0,
        selector: 0,
        ist: 0,
        flags: 0,
        offset_mid: 0,
        offset_high: 0,
        _zero: 0,
    };

    fn new(handler: u64, ist: u8) -> Self {
        Self {
            offset_low: handler as u16,
            selector: KERNEL_CODE,
            ist,
            // Present, ring 0 only, 64-bit interrupt gate (interrupts stay off).
            flags: 0x8E,
            offset_mid: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            _zero: 0,
        }
    }
}

static mut IDT: [IdtEntry; 256] = [IdtEntry::MISSING; 256];

const NAMES: [&str; 32] = [
    "divide by zero",
    "debug",
    "non-maskable interrupt",
    "breakpoint",
    "overflow",
    "bound range exceeded",
    "invalid instruction",
    "device not available",
    "double fault",
    "coprocessor segment overrun",
    "invalid TSS",
    "segment not present",
    "stack segment fault",
    "general protection fault",
    "page fault",
    "reserved",
    "x87 floating point error",
    "alignment check",
    "machine check",
    "SIMD floating point error",
    "virtualization exception",
    "control protection fault",
    "reserved",
    "reserved",
    "reserved",
    "reserved",
    "reserved",
    "reserved",
    "hypervisor injection",
    "VMM communication",
    "security exception",
    "reserved",
];

const BREAKPOINT: u64 = 3;
const DOUBLE_FAULT: u64 = 8;
const PAGE_FAULT: u64 = 14;

/// How many breakpoints have been handled (used by the self-tests).
pub static BREAKPOINTS: AtomicU64 = AtomicU64::new(0);
/// Address the self-tests expect an instruction fetch to fault at (0 = none).
static EXPECTED_EXEC_FAULT: AtomicU64 = AtomicU64::new(0);

/// Installs the exception handlers and masks the legacy interrupt controller.
pub fn init() {
    // SAFETY: runs once at boot, before any interrupt can be taken.
    unsafe {
        let idt = &raw mut IDT;
        for (vector, &handler) in isr_table.iter().enumerate() {
            let ist = if vector as u64 == DOUBLE_FAULT {
                DOUBLE_FAULT_IST
            } else {
                0
            };
            (*idt)[vector] = IdtEntry::new(handler, ist);
        }
        (*idt)[crate::apic::TIMER_VECTOR as usize] = IdtEntry::new(isr_timer, 0);
        (*idt)[crate::apic::SPURIOUS_VECTOR as usize] = IdtEntry::new(isr_spurious, 0);
        #[repr(C, packed)]
        struct Pointer {
            limit: u16,
            base: u64,
        }
        let pointer = Pointer {
            limit: (size_of::<[IdtEntry; 256]>() - 1) as u16,
            base: idt as u64,
        };
        asm!("lidt [{}]", in(reg) &raw const pointer, options(readonly, nostack, preserves_flags));

        // Mask every line of the old 8259 interrupt controllers. Timer and
        // device interrupts will come through the local APIC later.
        crate::cpu::outb(0x21, 0xFF);
        crate::cpu::outb(0xA1, 0xFF);
    }
}

fn read_cr2() -> u64 {
    let value: u64;
    // SAFETY: reading CR2 has no side effects.
    unsafe { asm!("mov {}, cr2", out(reg) value, options(nomem, nostack, preserves_flags)) };
    value
}

/// Called by `isr_common` for every CPU exception.
#[unsafe(no_mangle)]
extern "C" fn exception_dispatch(frame: &mut TrapFrame) {
    if frame.vector == crate::apic::TIMER_VECTOR as u64 {
        crate::apic::TICKS.fetch_add(1, Ordering::Relaxed);
        crate::apic::end_of_interrupt();
        crate::input::poll();
        if frame.cs & 3 == 3 {
            crate::process::timer_tick(frame);
        }
        return;
    }
    if frame.vector == crate::apic::SPURIOUS_VECTOR as u64 {
        return; // spurious interrupts need no acknowledgement
    }
    if frame.cs & 3 == 3 {
        // A user program crashed. Stop it; the kernel carries on.
        let cr2 = if frame.vector == PAGE_FAULT {
            read_cr2()
        } else {
            0
        };
        crate::process::user_exception(frame, describe_user_fault(frame, cr2));
        return;
    }
    if frame.vector == PAGE_FAULT && try_recover_probe(frame) {
        return;
    }
    match frame.vector {
        BREAKPOINT => {
            BREAKPOINTS.fetch_add(1, Ordering::Relaxed);
        }
        DOUBLE_FAULT => {
            if crate::selftest::expecting_stack_overflow() {
                crate::kprintln!("Stack guard page caught a kernel stack overflow");
                crate::selftest::finish(true);
            }
            crate::kprintln!();
            crate::kprintln!("KERNEL CRASH: double fault, most likely a kernel stack overflow");
            dump(frame);
            crate::cpu::halt_forever();
        }
        vector => {
            let name = NAMES.get(vector as usize).copied().unwrap_or("unknown");
            crate::kprintln!();
            crate::kprintln!("KERNEL CRASH: {name} (vector {vector})");
            if vector == PAGE_FAULT {
                describe_page_fault(frame.error_code, read_cr2());
            }
            dump(frame);
            if crate::selftest::running() {
                crate::selftest::finish(false);
            }
            crate::cpu::halt_forever();
        }
    }
}

/// Recovers from faults that the self-test probes cause on purpose.
fn try_recover_probe(frame: &mut TrapFrame) -> bool {
    let write_insn = &raw const probe_write_insn as u64;
    if frame.rip == write_insn {
        frame.rip = &raw const probe_write_fixup as u64;
        return true;
    }
    let expected = EXPECTED_EXEC_FAULT.load(Ordering::Relaxed);
    if expected != 0 && frame.rip == expected && frame.error_code & (1 << 4) != 0 {
        // Return to the caller of the blocked code with "faulted" in rax.
        // SAFETY: the faulting `call` just pushed a valid return address.
        frame.rip = unsafe { (frame.rsp as *const u64).read() };
        frame.rsp += 8;
        frame.rax = 1;
        return true;
    }
    false
}

/// What a user program did wrong, in plain words.
pub struct UserFault {
    pub what: &'static str,
    pub address: u64,
    pub kernel_memory: bool,
}

fn describe_user_fault(frame: &TrapFrame, cr2: u64) -> UserFault {
    match frame.vector {
        PAGE_FAULT => {
            let what = if frame.error_code & (1 << 4) != 0 {
                "tried to run code at"
            } else if frame.error_code & (1 << 1) != 0 {
                "tried to write to"
            } else {
                "tried to read from"
            };
            UserFault {
                what,
                address: cr2,
                kernel_memory: cr2 >= 0xFFFF_8000_0000_0000,
            }
        }
        13 => UserFault {
            what: "ran a forbidden instruction at",
            address: frame.rip,
            kernel_memory: false,
        },
        vector => UserFault {
            what: NAMES
                .get(vector as usize)
                .copied()
                .unwrap_or("unknown fault"),
            address: frame.rip,
            kernel_memory: false,
        },
    }
}

fn describe_page_fault(code: u64, address: u64) {
    let action = if code & (1 << 4) != 0 {
        "run code at"
    } else if code & (1 << 1) != 0 {
        "write to"
    } else {
        "read from"
    };
    let reason = if code & 1 != 0 {
        "the page forbids it"
    } else {
        "nothing is mapped there"
    };
    crate::kprintln!("  tried to {action} {address:#018x}: {reason}");
}

fn dump(frame: &TrapFrame) {
    crate::kprintln!(
        "  rip {:#018x}  rsp {:#018x}  error {:#x}",
        frame.rip,
        frame.rsp,
        frame.error_code
    );
    crate::kprintln!(
        "  rax {:#018x}  rbx {:#018x}  rcx {:#018x}",
        frame.rax,
        frame.rbx,
        frame.rcx
    );
    crate::kprintln!(
        "  rdx {:#018x}  rsi {:#018x}  rdi {:#018x}",
        frame.rdx,
        frame.rsi,
        frame.rdi
    );
}

/// Tries to write `value` to `addr`. Returns false if the page forbids it.
pub fn can_write(addr: *mut u8, value: u8) -> bool {
    // SAFETY: a fault on the write is recovered by the page fault handler.
    unsafe { probe_write_byte(addr, value) == 0 }
}

/// Tries to run the `ret` instruction stored at `addr`. Returns false if
/// the page is marked never-execute.
pub fn can_execute(addr: *const u8) -> bool {
    EXPECTED_EXEC_FAULT.store(addr as u64, Ordering::Relaxed);
    // SAFETY: `addr` holds a single `ret`; a fault is recovered.
    let faulted = unsafe { probe_exec(addr) } != 0;
    EXPECTED_EXEC_FAULT.store(0, Ordering::Relaxed);
    !faulted
}
