//! The Tazuvi user runtime: system calls for programs.
//!
//! A program can only do what its capabilities allow. Each capability sits
//! in a numbered slot that the kernel filled in when it started the program;
//! the program names the slot when it makes a request.

#![no_std]

use core::arch::asm;

const SYS_EXIT: u64 = 0;
const SYS_LOG: u64 = 1;
const SYS_CALL: u64 = 2;
const SYS_RECV: u64 = 3;
const SYS_REPLY: u64 = 4;

/// Errors the kernel can return (as negative numbers).
pub const NO_CAPABILITY: i64 = -1;
pub const NOT_PERMITTED: i64 = -2;

fn syscall(n: u64, a: u64, b: u64, c: u64, d: u64, e: u64) -> i64 {
    let ret: i64;
    // SAFETY: the `syscall` instruction enters the kernel, which validates
    // every argument. It clobbers rcx and r11.
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") n => ret,
            in("rdi") a,
            in("rsi") b,
            in("rdx") c,
            in("r10") d,
            in("r8") e,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    ret
}

/// Ends the program.
pub fn exit(code: i64) -> ! {
    syscall(SYS_EXIT, code as u64, 0, 0, 0, 0);
    unreachable!("the kernel never returns from exit");
}

/// Writes a line to the system log. Needs a Log capability in `slot`.
pub fn log(slot: u64, text: &str) -> i64 {
    syscall(SYS_LOG, slot, text.as_ptr() as u64, text.len() as u64, 0, 0)
}

/// Sends `message` to the service behind the endpoint in `slot` and waits
/// for its answer. Returns the reply length, or a negative error.
pub fn call(slot: u64, message: &[u8], reply: &mut [u8]) -> i64 {
    syscall(
        SYS_CALL,
        slot,
        message.as_ptr() as u64,
        message.len() as u64,
        reply.as_mut_ptr() as u64,
        reply.len() as u64,
    )
}

/// Waits for a message on the endpoint in `slot`. Returns its length.
pub fn recv(slot: u64, buffer: &mut [u8]) -> i64 {
    syscall(
        SYS_RECV,
        slot,
        buffer.as_mut_ptr() as u64,
        buffer.len() as u64,
        0,
        0,
    )
}

/// Answers the last message received.
pub fn reply(message: &[u8]) -> i64 {
    syscall(
        SYS_REPLY,
        message.as_ptr() as u64,
        message.len() as u64,
        0,
        0,
        0,
    )
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    exit(101)
}
