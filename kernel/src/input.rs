//! Keyboard and serial input.
//!
//! The PS/2 keyboard and the serial port are polled on every timer tick
//! (100 times a second) and the bytes are queued here until a program with
//! a Console capability reads them. Polling keeps the kernel free of
//! interrupt routing for now; it moves into sandboxed drivers later.

use crate::cpu::inb;
use crate::sync::SpinLock;

const COM1: u16 = 0x3F8;
const PS2_DATA: u16 = 0x60;
const PS2_STATUS: u16 = 0x64;

const CAPACITY: usize = 256;

struct Input {
    queue: [u8; CAPACITY],
    head: usize,
    len: usize,
    keyboard: Keyboard,
}

static INPUT: SpinLock<Input> = SpinLock::new(Input {
    queue: [0; CAPACITY],
    head: 0,
    len: 0,
    keyboard: Keyboard::new(),
});

impl Input {
    fn push(&mut self, byte: u8) {
        if self.len < CAPACITY {
            self.queue[(self.head + self.len) % CAPACITY] = byte;
            self.len += 1;
        }
    }
}

/// Moves any waiting bytes from the hardware into the queue.
pub fn poll() {
    let mut input = INPUT.lock();
    // Serial port: stop reading while the queue is full, so the sender's
    // bytes wait in the port instead of being lost.
    // SAFETY: COM1's line status and data registers; reading data only
    // takes the byte that is waiting.
    while input.len < CAPACITY && unsafe { inb(COM1 + 5) } & 0x01 != 0 {
        let byte = unsafe { inb(COM1) };
        input.push(byte);
    }
    // PS/2 keyboard, through the 8042 controller.
    for _ in 0..16 {
        // SAFETY: the 8042's status and data ports.
        let status = unsafe { inb(PS2_STATUS) };
        if status & 0x01 == 0 {
            break;
        }
        let code = unsafe { inb(PS2_DATA) };
        if status & 0x20 != 0 {
            continue; // from the mouse, not the keyboard
        }
        if let Some(byte) = input.keyboard.translate(code) {
            input.push(byte);
        }
    }
}

/// Takes up to `out.len()` queued bytes. Returns how many were taken.
pub fn take(out: &mut [u8]) -> usize {
    let mut input = INPUT.lock();
    let n = out.len().min(input.len);
    for byte in out.iter_mut().take(n) {
        *byte = input.queue[input.head];
        input.head = (input.head + 1) % CAPACITY;
        input.len -= 1;
    }
    n
}

pub fn available() -> bool {
    INPUT.lock().len > 0
}

/// Turns PS/2 scan codes (set 1, which the 8042 produces by default) into
/// ASCII for a US keyboard layout.
struct Keyboard {
    shift: bool,
    ctrl: bool,
    caps_lock: bool,
    extended: bool,
}

const NORMAL: &[u8; 58] =
    b"\0\x1b1234567890-=\x08\tqwertyuiop[]\n\0asdfghjkl;'`\0\\zxcvbnm,./\0*\0 ";
const SHIFTED: &[u8; 58] =
    b"\0\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\0ASDFGHJKL:\"~\0|ZXCVBNM<>?\0*\0 ";

impl Keyboard {
    const fn new() -> Self {
        Self {
            shift: false,
            ctrl: false,
            caps_lock: false,
            extended: false,
        }
    }

    fn translate(&mut self, code: u8) -> Option<u8> {
        if code == 0xE0 {
            self.extended = true;
            return None;
        }
        let extended = core::mem::replace(&mut self.extended, false);
        let released = code & 0x80 != 0;
        let key = code & 0x7F;
        match key {
            0x2A | 0x36 => self.shift = !released,
            0x1D => self.ctrl = !released,
            0x3A if !released => self.caps_lock = !self.caps_lock,
            _ if released || extended => {}
            _ => {
                let table = if self.shift { SHIFTED } else { NORMAL };
                let mut byte = *table.get(key as usize)?;
                if byte == 0 {
                    return None;
                }
                if self.caps_lock && byte.is_ascii_alphabetic() {
                    byte ^= 0x20;
                }
                if self.ctrl && byte.is_ascii_alphabetic() {
                    byte = byte.to_ascii_lowercase() - b'a' + 1;
                }
                return Some(byte);
            }
        }
        None
    }
}
