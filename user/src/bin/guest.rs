//! Borrows a Log capability from the keeper, uses it, and checks it stops
//! working once the keeper takes it back.
//! Capabilities: slot 1 = send to the keeper endpoint. Nothing else.

#![no_std]
#![no_main]

use tazuvi::{NO_CAPABILITY, call, call_with_slot, exit, log};

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    // No Log capability yet: refused.
    if log(0, "this must not print") != NO_CAPABILITY {
        exit(1);
    }
    // Ask the keeper to lend one into slot 0.
    let mut reply = [0u8; 16];
    let n = call_with_slot(1, b"may I log?", &mut reply, 0);
    if n < 0 || &reply[..n as usize] != b"granted" {
        exit(2);
    }
    if log(
        0,
        "the keeper lent me a Log capability, so I can write here",
    ) != 0
    {
        exit(3);
    }
    let n = call(1, b"done", &mut reply);
    if n < 0 || &reply[..n as usize] != b"revoked" {
        exit(4);
    }
    // Taken back: refused again.
    if log(0, "this must not print either") != NO_CAPABILITY {
        exit(5);
    }
    exit(0);
}
