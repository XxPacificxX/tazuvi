//! A hostile program with no capabilities at all. Everything it tries
//! must be refused, and its attack on kernel memory must only crash itself.

#![no_std]
#![no_main]

use tazuvi::{call, exit, log};

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    // No Log capability: this must be refused.
    log(0, "intruder: I should not be able to print this");

    // No endpoint capability: this must be refused too.
    let mut reply = [0u8; 16];
    call(1, b"let me in", &mut reply);

    // Try to read the kernel's code directly.
    // SAFETY: none. This is the attack; the CPU must stop it.
    let byte = unsafe { core::ptr::read_volatile(0xFFFF_FFFF_8000_0000 as *const u8) };
    exit(byte as i64);
}
