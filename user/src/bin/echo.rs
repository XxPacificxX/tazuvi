//! A tiny service: answers every message with the same text in capitals.
//! Capabilities: slot 0 = Log, slot 1 = receive on the echo endpoint.

#![no_std]
#![no_main]

use tazuvi::{log, recv, reply};

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    log(0, "echo service ready");
    let mut buffer = [0u8; 256];
    loop {
        let n = recv(1, &mut buffer);
        if n < 0 {
            continue;
        }
        let message = &mut buffer[..n as usize];
        message.make_ascii_uppercase();
        reply(message);
    }
}
