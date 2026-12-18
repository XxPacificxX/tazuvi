//! Driver for the first serial port (COM1). Serial output is the kernel's
//! most reliable log: it works before graphics and is what automated tests read.

use crate::cpu::{inb, outb};
use core::fmt;

const COM1: u16 = 0x3F8;

pub struct Serial {
    ready: bool,
}

impl Serial {
    pub const fn new() -> Self {
        Self { ready: false }
    }

    /// Sets the port to 115200 baud, 8 data bits, no parity, 1 stop bit.
    pub fn init(&mut self) {
        // SAFETY: these are the standard 16550 UART setup writes for COM1.
        unsafe {
            outb(COM1 + 1, 0x00); // No interrupts.
            outb(COM1 + 3, 0x80); // Enable the baud rate divisor.
            outb(COM1, 0x01); // Divisor 1 = 115200 baud.
            outb(COM1 + 1, 0x00);
            outb(COM1 + 3, 0x03); // 8 bits, no parity, one stop bit.
            outb(COM1 + 2, 0xC7); // Enable and clear the FIFO.
            outb(COM1 + 4, 0x03); // Data terminal ready, request to send.
        }
        self.ready = true;
    }

    fn write_byte(&mut self, byte: u8) {
        if !self.ready {
            return;
        }
        // Wait for the transmit buffer to empty, but never forever.
        for _ in 0..100_000 {
            // SAFETY: reading the line status register has no side effects.
            if unsafe { inb(COM1 + 5) } & 0x20 != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        // SAFETY: writing the data register sends one byte.
        unsafe { outb(COM1, byte) };
    }
}

impl fmt::Write for Serial {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            if byte == b'\n' {
                self.write_byte(b'\r');
            }
            self.write_byte(byte);
        }
        Ok(())
    }
}
