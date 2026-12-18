//! The physical frame allocator: hands out 4 KiB pages of RAM.
//!
//! Free memory is taken from the bootloader's memory map. Fresh frames are
//! handed out from the start of each region, and freed frames go onto a
//! linked list stored inside the free frames themselves. Every frame is
//! zeroed before it is handed out, so no data can leak from one owner to
//! the next.

use super::{PAGE_SIZE, align_down, align_up, phys_to_virt};
use crate::sync::SpinLock;

const MAX_REGIONS: usize = 128;

#[derive(Clone, Copy)]
struct Region {
    next: u64,
    end: u64,
}

struct FrameAllocator {
    regions: [Region; MAX_REGIONS],
    count: usize,
    current: usize,
    /// Physical address of the first freed frame, or 0 for none.
    free_list: u64,
    total: u64,
    used: u64,
}

static ALLOCATOR: SpinLock<FrameAllocator> = SpinLock::new(FrameAllocator {
    regions: [Region { next: 0, end: 0 }; MAX_REGIONS],
    count: 0,
    current: 0,
    free_list: 0,
    total: 0,
    used: 0,
});

/// Adds a range of usable RAM. Called once per usable memory-map entry.
pub fn add_region(base: u64, length: u64) {
    let start = align_up(base, PAGE_SIZE).max(PAGE_SIZE); // never hand out frame 0
    let end = align_down(base + length, PAGE_SIZE);
    if end <= start {
        return;
    }
    let mut a = ALLOCATOR.lock();
    if a.count == MAX_REGIONS {
        return;
    }
    let index = a.count;
    a.regions[index] = Region { next: start, end };
    a.count += 1;
    a.total += (end - start) / PAGE_SIZE;
}

/// Allocates one zeroed 4 KiB frame and returns its physical address.
pub fn alloc() -> Option<u64> {
    let mut a = ALLOCATOR.lock();
    let frame = if a.free_list != 0 {
        let frame = a.free_list;
        // SAFETY: free frames store the address of the next free frame.
        a.free_list = unsafe { phys_to_virt::<u64>(frame).read() };
        frame
    } else {
        loop {
            let current = a.current;
            if current >= a.count {
                return None;
            }
            let region = &mut a.regions[current];
            if region.next < region.end {
                let frame = region.next;
                region.next += PAGE_SIZE;
                break frame;
            }
            a.current += 1;
        }
    };
    a.used += 1;
    drop(a);
    // SAFETY: the frame is ours now and is mapped through the direct map.
    unsafe { core::ptr::write_bytes(phys_to_virt::<u8>(frame), 0, PAGE_SIZE as usize) };
    Some(frame)
}

/// Returns a frame to the allocator.
///
/// # Safety
/// `frame` must have come from [`alloc`] and must no longer be in use.
pub unsafe fn free(frame: u64) {
    let mut a = ALLOCATOR.lock();
    // SAFETY: the caller gave the frame back, so we may store the list in it.
    unsafe { phys_to_virt::<u64>(frame).write(a.free_list) };
    a.free_list = frame;
    a.used -= 1;
}

/// (total frames, frames in use)
pub fn stats() -> (u64, u64) {
    let a = ALLOCATOR.lock();
    (a.total, a.used)
}
