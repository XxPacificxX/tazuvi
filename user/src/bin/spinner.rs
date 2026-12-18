//! A program that never gives up the CPU. Without a timer it would freeze
//! the whole system; with one, the kernel takes the CPU back and finally
//! stops it when it uses up its CPU time limit.
//! Capabilities: slot 0 = Log.

#![no_std]
#![no_main]

use tazuvi::log;

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    log(0, "I will never give up the CPU");
    loop {
        core::hint::spin_loop();
    }
}
