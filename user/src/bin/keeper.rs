//! A service that lends out a Log capability on request and takes it back
//! when the borrower says it is done.
//! Capabilities: slot 0 = Log, slot 1 = receive on the keeper endpoint,
//! slot 2 = a Log capability to lend out.

#![no_std]
#![no_main]

use tazuvi::{log, recv, reply, reply_lending, revoke};

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    log(0, "keeper service ready");
    let mut buffer = [0u8; 64];
    loop {
        let n = recv(1, &mut buffer);
        if n < 0 {
            continue;
        }
        match &buffer[..n as usize] {
            b"may I log?" => {
                reply_lending(b"granted", 2);
            }
            b"done" => {
                revoke(2);
                reply(b"revoked");
            }
            _ => {
                reply(b"unknown request");
            }
        }
    }
}
