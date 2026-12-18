//! The system call entry point.
//!
//! User programs enter the kernel with the `syscall` instruction. The entry
//! stub switches to the kernel's trap stack and saves the program's registers
//! in the same [`TrapFrame`] layout exceptions use, so both paths return to
//! user mode the same way (and the kernel can switch to a different program
//! simply by loading that program's saved frame).

use core::arch::{asm, global_asm};

use crate::gdt::{KERNEL_CODE, USER_CODE, USER_DATA};
use crate::interrupts::TrapFrame;

/// Kernel stack used while handling system calls and user exceptions.
#[unsafe(no_mangle)]
static mut SYSCALL_KERNEL_RSP: u64 = 0;
#[unsafe(no_mangle)]
static mut SYSCALL_USER_RSP: u64 = 0;

global_asm!(
    r#"
.section .text
.global syscall_entry
syscall_entry:
    mov [rip + SYSCALL_USER_RSP], rsp
    mov rsp, [rip + SYSCALL_KERNEL_RSP]
    push {user_ss}
    push qword ptr [rip + SYSCALL_USER_RSP]
    push r11
    push {user_cs}
    push rcx
    push 0
    push 0x80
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
    call syscall_dispatch
    jmp isr_return

// Starts or resumes a user program from a saved frame. Never returns.
.global resume_user
resume_user:
    mov rsp, rdi
    jmp isr_return
"#,
    user_ss = const USER_DATA as u64,
    user_cs = const USER_CODE as u64,
);

unsafe extern "C" {
    fn syscall_entry();
    fn resume_user(frame: *const TrapFrame) -> !;
}

const EFER: u32 = 0xC000_0080;
const STAR: u32 = 0xC000_0081;
const LSTAR: u32 = 0xC000_0082;
const FMASK: u32 = 0xC000_0084;

unsafe fn wrmsr(msr: u32, value: u64) {
    unsafe {
        asm!("wrmsr", in("ecx") msr, in("eax") value as u32, in("edx") (value >> 32) as u32, options(nostack, preserves_flags))
    };
}

unsafe fn rdmsr(msr: u32) -> u64 {
    let (low, high): (u32, u32);
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags))
    };
    ((high as u64) << 32) | low as u64
}

/// Turns on the `syscall` instruction. `stack_top` is the kernel stack used
/// for every entry from user mode.
pub fn init(stack_top: u64) {
    // SAFETY: boot-time setup on one CPU with interrupts off.
    unsafe {
        SYSCALL_KERNEL_RSP = stack_top;
        wrmsr(EFER, rdmsr(EFER) | 1); // System Call Enable
        // Kernel CS for syscall; user segments are based at 0x10 for sysret.
        wrmsr(STAR, ((0x10u64) << 48) | ((KERNEL_CODE as u64) << 32));
        wrmsr(LSTAR, syscall_entry as *const () as u64);
        // Clear these flags on entry: interrupts, trap, direction, nested
        // task, and alignment check (so SMAP stays in force in the kernel).
        wrmsr(FMASK, 0x0004_4700);
    }
}

/// Jumps into user mode with the given frame.
pub fn enter_user(frame: &TrapFrame) -> ! {
    // SAFETY: the frame was built by the process manager for ring 3.
    unsafe { resume_user(frame) }
}

#[unsafe(no_mangle)]
extern "C" fn syscall_dispatch(frame: &mut TrapFrame) {
    crate::process::syscall(frame);
}
