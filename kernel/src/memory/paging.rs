//! The kernel's own page tables.
//!
//! At boot we build fresh 4-level page tables instead of keeping the
//! bootloader's, so that every page has exactly the permissions it needs:
//!
//! - kernel code: read + execute, never writable
//! - kernel constants and boot data: read only, never executable
//! - kernel variables: read + write, never executable
//! - the direct map of physical memory: never executable, and read only
//!   where it aliases the kernel image (so code can't be patched through it)
//! - kernel stacks: with an unmapped guard page below, so an overflow faults
//!   instead of silently corrupting memory

use super::{PAGE_SIZE, align_down, align_up, frames, phys_to_virt};

pub const PRESENT: u64 = 1;
pub const WRITABLE: u64 = 1 << 1;
pub const WRITE_THROUGH: u64 = 1 << 3;
pub const HUGE: u64 = 1 << 7;
/// In a 4 KiB entry bit 7 selects the PAT entry; with WRITE_THROUGH it picks
/// Limine's write-combining slot, which is right for framebuffers.
pub const PAT_4K: u64 = 1 << 7;
pub const NO_EXECUTE: u64 = 1 << 63;

const ADDRESS_MASK: u64 = 0x000F_FFFF_FFFF_F000;
const HUGE_SIZE: u64 = 2 * 1024 * 1024;

pub struct AddressSpace {
    pml4: u64,
}

impl AddressSpace {
    pub fn new() -> Option<Self> {
        Some(Self {
            pml4: frames::alloc()?,
        })
    }

    /// Walks down to the table at `depth` (3 = PDPT .. 1 = PT) for `virt`,
    /// creating missing tables on the way.
    fn table_for(&mut self, virt: u64, depth: u32) -> &mut [u64; 512] {
        let mut table = self.pml4;
        for level in (depth + 1..=4).rev() {
            let index = ((virt >> (12 + 9 * (level - 1))) & 0x1FF) as usize;
            // SAFETY: page tables are frames we own, reached through the direct map.
            let entries = unsafe { &mut *phys_to_virt::<[u64; 512]>(table) };
            let entry = entries[index];
            if entry & PRESENT == 0 {
                let next = frames::alloc().expect("out of memory for page tables");
                // Intermediate tables allow everything; the final entry decides.
                entries[index] = next | PRESENT | WRITABLE;
                table = next;
            } else {
                assert!(entry & HUGE == 0, "overlapping mapping at {virt:#x}");
                table = entry & ADDRESS_MASK;
            }
        }
        // SAFETY: as above.
        unsafe { &mut *phys_to_virt::<[u64; 512]>(table) }
    }

    pub fn map_4k(&mut self, virt: u64, phys: u64, flags: u64) {
        let table = self.table_for(virt, 1);
        let index = ((virt >> 12) & 0x1FF) as usize;
        assert!(table[index] & PRESENT == 0, "page {virt:#x} mapped twice");
        table[index] = (phys & ADDRESS_MASK) | flags | PRESENT;
    }

    fn map_2m(&mut self, virt: u64, phys: u64, flags: u64) {
        let table = self.table_for(virt, 2);
        let index = ((virt >> 21) & 0x1FF) as usize;
        assert!(table[index] & PRESENT == 0, "page {virt:#x} mapped twice");
        table[index] = (phys & ADDRESS_MASK) | flags | PRESENT | HUGE;
    }

    /// Maps a physical range, using 2 MiB pages where alignment allows.
    /// Pages that are already mapped are left alone, because memory-map
    /// entries can share a page at their edges.
    pub fn map_range(&mut self, virt: u64, phys: u64, length: u64, flags: u64, allow_huge: bool) {
        let mut offset = 0;
        let length = align_up(length, PAGE_SIZE);
        while offset < length {
            let (v, p) = (virt + offset, phys + offset);
            let aligned = v % HUGE_SIZE == 0 && p % HUGE_SIZE == 0 && length - offset >= HUGE_SIZE;
            if allow_huge && aligned && self.huge_slot_free(v) {
                self.map_2m(v, p, flags);
                offset += HUGE_SIZE;
                continue;
            }
            if self.flags_of(v).is_none() {
                self.map_4k(v, p, flags);
            }
            offset += PAGE_SIZE;
        }
    }

    fn huge_slot_free(&mut self, virt: u64) -> bool {
        let table = self.table_for(virt, 2);
        table[((virt >> 21) & 0x1FF) as usize] & PRESENT == 0
    }

    /// Returns the leaf entry flags for `virt`, or None if it is unmapped.
    pub fn flags_of(&self, virt: u64) -> Option<u64> {
        let mut table = self.pml4;
        for level in (1..=4).rev() {
            let index = ((virt >> (12 + 9 * (level - 1))) & 0x1FF) as usize;
            // SAFETY: walking our own tables through the direct map.
            let entry = unsafe { (*phys_to_virt::<[u64; 512]>(table))[index] };
            if entry & PRESENT == 0 {
                return None;
            }
            if level == 1 || entry & HUGE != 0 {
                return Some(entry & !ADDRESS_MASK);
            }
            table = entry & ADDRESS_MASK;
        }
        None
    }

    /// Makes this the active address space.
    ///
    /// # Safety
    /// The tables must map everything the running code touches next,
    /// including its own code, stack and data.
    pub unsafe fn activate(&self) {
        // SAFETY: guaranteed by the caller.
        unsafe {
            core::arch::asm!("mov cr3, {}", in(reg) self.pml4, options(nostack, preserves_flags))
        };
    }
}

/// Maps a stack of `pages` pages ending at `top`, leaving the page just
/// below it unmapped as a guard. Returns the stack's top address.
pub fn map_stack(space: &mut AddressSpace, guard_base: u64, pages: u64) -> u64 {
    let start = guard_base + PAGE_SIZE; // guard page stays unmapped
    for i in 0..pages {
        let frame = frames::alloc().expect("out of memory for kernel stack");
        space.map_4k(start + i * PAGE_SIZE, frame, WRITABLE | NO_EXECUTE);
    }
    start + pages * PAGE_SIZE
}

pub fn page_range(start: u64, end: u64) -> (u64, u64) {
    (align_down(start, PAGE_SIZE), align_up(end, PAGE_SIZE))
}
