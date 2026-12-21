//! A text console drawn straight onto the screen's framebuffer.

use core::fmt;
use font8x8::legacy::BASIC_LEGACY;

/// Each 8x8 font pixel is drawn as a SCALE x SCALE block so text is readable.
const SCALE: usize = 2;
const CELL: usize = 8 * SCALE;
const MARGIN: usize = 16;

pub const BACKGROUND: u32 = 0x000B_1120;
pub const TEXT: u32 = 0x00D8_DEE9;
pub const ACCENT: u32 = 0x0058_C4DC;
pub const GOOD: u32 = 0x0073_D08A;
pub const WARN: u32 = 0x00F2_C14E;

pub struct Console {
    base: *mut u32,
    width: usize,
    height: usize,
    /// Pixels per row, which can be wider than the visible width.
    stride: usize,
    col: usize,
    row: usize,
    color: u32,
}

// SAFETY: the framebuffer is plain memory owned by the console, and the
// console itself is only reached through a lock.
unsafe impl Send for Console {}

impl Console {
    pub const fn empty() -> Self {
        Self {
            base: core::ptr::null_mut(),
            width: 0,
            height: 0,
            stride: 0,
            col: 0,
            row: 0,
            color: TEXT,
        }
    }

    /// Takes over a 32-bit-per-pixel framebuffer and clears it.
    ///
    /// # Safety
    /// `base` must point to a mapped framebuffer of `pitch * height` bytes.
    pub unsafe fn init(&mut self, base: *mut u32, width: usize, height: usize, pitch: usize) {
        self.base = base;
        self.width = width;
        self.height = height;
        self.stride = pitch / 4;
        self.clear();
    }

    /// Follows the framebuffer to a new virtual address after the kernel
    /// moves its direct map of physical memory from `old` to `new`.
    pub fn move_framebuffer(&mut self, old: u64, new: u64) {
        if !self.base.is_null() {
            self.base = (self.base as u64 - old + new) as *mut u32;
        }
    }

    pub fn set_color(&mut self, color: u32) {
        self.color = color;
    }

    fn columns(&self) -> usize {
        self.width.saturating_sub(2 * MARGIN) / CELL
    }

    fn rows(&self) -> usize {
        self.height.saturating_sub(2 * MARGIN) / CELL
    }

    pub fn clear(&mut self) {
        for y in 0..self.height {
            for x in 0..self.width {
                self.put_pixel(x, y, BACKGROUND);
            }
        }
        self.col = 0;
        self.row = 0;
    }

    fn put_pixel(&mut self, x: usize, y: usize, color: u32) {
        if self.base.is_null() || x >= self.width || y >= self.height {
            return;
        }
        // SAFETY: x and y are inside the framebuffer we were given.
        unsafe { self.base.add(y * self.stride + x).write_volatile(color) };
    }

    fn draw_glyph(&mut self, byte: u8) {
        let glyph = BASIC_LEGACY[(byte & 0x7F) as usize];
        let x0 = MARGIN + self.col * CELL;
        let y0 = MARGIN + self.row * CELL;
        for (gy, bits) in glyph.iter().enumerate() {
            for gx in 0..8 {
                let color = if bits & (1 << gx) != 0 {
                    self.color
                } else {
                    BACKGROUND
                };
                for dy in 0..SCALE {
                    for dx in 0..SCALE {
                        self.put_pixel(x0 + gx * SCALE + dx, y0 + gy * SCALE + dy, color);
                    }
                }
            }
        }
    }

    fn newline(&mut self) {
        self.col = 0;
        self.row += 1;
        if self.row >= self.rows() {
            self.scroll();
            self.row = self.rows().saturating_sub(1);
        }
    }

    /// Moves every text line up by one and blanks the last line.
    fn scroll(&mut self) {
        if self.base.is_null() {
            return;
        }
        let line_pixels = CELL * self.stride;
        let top = MARGIN * self.stride;
        let text_pixels = self.rows() * line_pixels;
        // SAFETY: both ranges lie inside the framebuffer; `copy` handles overlap.
        unsafe {
            core::ptr::copy(
                self.base.add(top + line_pixels),
                self.base.add(top),
                text_pixels - line_pixels,
            );
        }
        let last = MARGIN + (self.rows() - 1) * CELL;
        for y in last..last + CELL {
            for x in 0..self.width {
                self.put_pixel(x, y, BACKGROUND);
            }
        }
    }

    fn write_byte(&mut self, byte: u8) {
        if self.base.is_null() {
            return;
        }
        match byte {
            b'\n' => self.newline(),
            b'\r' => self.col = 0,
            // Backspace: step back one cell; the next character overwrites it.
            0x08 => self.col = self.col.saturating_sub(1),
            // Form feed: clear the screen.
            0x0C => self.clear(),
            byte => {
                if self.col >= self.columns() {
                    self.newline();
                }
                self.draw_glyph(byte);
                self.col += 1;
            }
        }
    }
}

impl fmt::Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            // The font only covers ASCII, so show anything else as '?'.
            self.write_byte(if c.is_ascii() { c as u8 } else { b'?' });
        }
        Ok(())
    }
}
