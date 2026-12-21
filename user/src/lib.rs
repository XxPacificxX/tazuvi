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
const SYS_REVOKE: u64 = 6;
const SYS_READ: u64 = 7;
const SYS_WRITE: u64 = 8;
const SYS_PROCESSES: u64 = 9;
const SYS_UPTIME: u64 = 10;
const SYS_INSPECT: u64 = 11;
/// "No slot" for calls where passing a capability is optional.
const NO_SLOT: u64 = u64::MAX;

/// Errors the kernel can return (as negative numbers).
pub const NO_CAPABILITY: i64 = -1;
pub const NOT_PERMITTED: i64 = -2;

fn syscall(n: u64, a: u64, b: u64, c: u64, d: u64, e: u64) -> i64 {
    syscall6(n, a, b, c, d, e, 0)
}

fn syscall6(n: u64, a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> i64 {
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
            in("r9") f,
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
    call_with_slot(slot, message, reply, NO_SLOT)
}

/// Like [`call`], and if the service lends a capability with its reply, the
/// kernel puts it in `receive_slot` (which must be empty).
pub fn call_with_slot(slot: u64, message: &[u8], reply: &mut [u8], receive_slot: u64) -> i64 {
    syscall6(
        SYS_CALL,
        slot,
        message.as_ptr() as u64,
        message.len() as u64,
        reply.as_mut_ptr() as u64,
        reply.len() as u64,
        receive_slot,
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
    reply_lending(message, NO_SLOT)
}

/// Answers the last message and lends the caller a copy of the capability
/// in `lend_slot`. The copy can be taken back later with [`revoke`].
pub fn reply_lending(message: &[u8], lend_slot: u64) -> i64 {
    syscall(
        SYS_REPLY,
        message.as_ptr() as u64,
        message.len() as u64,
        lend_slot,
        0,
        0,
    )
}

/// Takes back every copy lent out from the capability in `slot`.
pub fn revoke(slot: u64) -> i64 {
    syscall(SYS_REVOKE, slot, 0, 0, 0, 0)
}

/// Waits for keys and copies them into `buffer`. Returns how many arrived.
/// Needs a Console capability in `slot`.
pub fn read(slot: u64, buffer: &mut [u8]) -> i64 {
    syscall(
        SYS_READ,
        slot,
        buffer.as_mut_ptr() as u64,
        buffer.len() as u64,
        0,
        0,
    )
}

/// Writes text straight to the screen (at most 256 bytes at a time).
/// Needs a Console capability in `slot`.
pub fn write(slot: u64, text: &[u8]) -> i64 {
    let mut written = 0;
    for chunk in text.chunks(256) {
        let n = syscall(
            SYS_WRITE,
            slot,
            chunk.as_ptr() as u64,
            chunk.len() as u64,
            0,
            0,
        );
        if n < 0 {
            return n;
        }
        written += n;
    }
    written
}

/// Fills `buffer` with a table of running programs. Returns its length.
/// Needs a SystemInfo capability in `slot`.
pub fn processes(slot: u64, buffer: &mut [u8]) -> i64 {
    syscall(
        SYS_PROCESSES,
        slot,
        buffer.as_mut_ptr() as u64,
        buffer.len() as u64,
        0,
        0,
    )
}

/// Milliseconds since the system started.
pub fn uptime_ms() -> u64 {
    syscall(SYS_UPTIME, 0, 0, 0, 0, 0) as u64
}

/// What one of this program's own slots holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Empty,
    Log,
    Endpoint { id: u8, send: bool, receive: bool },
    Console,
    SystemInfo,
    Unknown,
}

/// Looks at a slot. The second value is true if the capability was lent
/// by another program. Returns None past the last slot.
pub fn inspect(slot: u64) -> Option<(Held, bool)> {
    let code = syscall(SYS_INSPECT, slot, 0, 0, 0, 0);
    if code < 0 {
        return None;
    }
    let held = match code & 0xFF {
        0 => Held::Empty,
        1 => Held::Log,
        2 => Held::Endpoint {
            id: (code >> 8) as u8,
            send: (code >> 16) & 1 != 0,
            receive: (code >> 16) & 2 != 0,
        },
        3 => Held::Console,
        4 => Held::SystemInfo,
        _ => Held::Unknown,
    };
    Some((held, (code >> 24) & 1 != 0))
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    exit(101)
}
