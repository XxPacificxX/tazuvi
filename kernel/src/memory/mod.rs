//! Physical memory, page tables and kernel stacks.

pub mod frames;
pub mod paging;

use core::sync::atomic::{AtomicU64, Ordering};

pub const PAGE_SIZE: u64 = 4096;

/// Where the bootloader mapped all of physical memory (the "higher half
/// direct map"). Physical address `p` is visible at `HHDM + p`.
static HHDM: AtomicU64 = AtomicU64::new(0);

pub fn set_hhdm(offset: u64) {
    HHDM.store(offset, Ordering::Relaxed);
}

pub fn hhdm() -> u64 {
    HHDM.load(Ordering::Relaxed)
}

/// Converts a physical address to a pointer the kernel can use.
pub fn phys_to_virt<T>(phys: u64) -> *mut T {
    (hhdm() + phys) as *mut T
}

pub const fn align_down(value: u64, align: u64) -> u64 {
    value & !(align - 1)
}

pub const fn align_up(value: u64, align: u64) -> u64 {
    (value + align - 1) & !(align - 1)
}
