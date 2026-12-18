//! Talks to the echo service, then checks the kernel refuses what it was
//! never given. Capabilities: slot 0 = Log, slot 1 = send to the echo endpoint.

#![no_std]
#![no_main]

use tazuvi::{NO_CAPABILITY, NOT_PERMITTED, call, exit, log, recv};

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    log(0, "sending \"hello from pinger\" to the echo service");
    let mut reply = [0u8; 256];
    let n = call(1, b"hello from pinger", &mut reply);
    if n < 0 || &reply[..n as usize] != b"HELLO FROM PINGER" {
        log(0, "wrong reply from the echo service");
        exit(1);
    }
    log(0, "got the right reply: HELLO FROM PINGER");

    // We may send on the echo endpoint, but not receive on it.
    let mut buffer = [0u8; 16];
    if recv(1, &mut buffer) != NOT_PERMITTED {
        exit(2);
    }
    log(
        0,
        "listening on the echo endpoint was refused, as it should be",
    );

    // Slot 5 is empty: we were never given anything there.
    if log(5, "this must not print") != NO_CAPABILITY {
        exit(3);
    }
    log(0, "using empty slot 5 was refused, as it should be");
    exit(0);
}
