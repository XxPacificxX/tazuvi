//! Loads user programs from ELF files.
//!
//! The loader is strict on purpose. It refuses programs that ask for memory
//! that is both writable and executable, that overlap themselves, that reach
//! into the kernel's half of the address space, or that use the lowest 64 KiB
//! (so a null pointer can never point at valid memory).

use crate::memory::paging::{AddressSpace, NO_EXECUTE, USER, USER_TOP, WRITABLE};
use crate::memory::{PAGE_SIZE, align_down, align_up, frames, phys_to_virt};

const LOWEST_ADDRESS: u64 = 0x1_0000;
const PT_LOAD: u32 = 1;
const PF_X: u32 = 1;
const PF_W: u32 = 2;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}
fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

/// Maps the program into `space` and returns its entry point.
pub fn load(space: &mut AddressSpace, image: &[u8]) -> Result<u64, &'static str> {
    if image.get(0..4) != Some(b"\x7fELF".as_slice())
        || image.get(4) != Some(&2)
        || image.get(5) != Some(&1)
    {
        return Err("not a 64-bit little-endian ELF file");
    }
    if u16_at(image, 16) != Some(2) || u16_at(image, 18) != Some(0x3E) {
        return Err("not an x86_64 executable");
    }
    let entry = u64_at(image, 24).ok_or("truncated header")?;
    let phoff = u64_at(image, 32).ok_or("truncated header")? as usize;
    let phentsize = u16_at(image, 54).ok_or("truncated header")? as usize;
    let phnum = u16_at(image, 56).ok_or("truncated header")? as usize;

    let mut entry_ok = false;
    for i in 0..phnum {
        let ph = phoff
            .checked_add(i * phentsize)
            .ok_or("bad program header")?;
        if u32_at(image, ph).ok_or("bad program header")? != PT_LOAD {
            continue;
        }
        let flags = u32_at(image, ph + 4).ok_or("bad program header")?;
        let offset = u64_at(image, ph + 8).ok_or("bad program header")? as usize;
        let vaddr = u64_at(image, ph + 16).ok_or("bad program header")?;
        let filesz = u64_at(image, ph + 32).ok_or("bad program header")? as usize;
        let memsz = u64_at(image, ph + 40).ok_or("bad program header")?;

        let end = vaddr.checked_add(memsz).ok_or("segment wraps around")?;
        if vaddr < LOWEST_ADDRESS || end > USER_TOP {
            return Err("segment outside user memory");
        }
        if filesz as u64 > memsz || offset.checked_add(filesz).is_none_or(|e| e > image.len()) {
            return Err("segment data out of bounds");
        }
        if flags & PF_W != 0 && flags & PF_X != 0 {
            return Err("segment is both writable and executable");
        }
        if flags & PF_X != 0 && (vaddr..end).contains(&entry) {
            entry_ok = true;
        }

        let mut page_flags = USER;
        if flags & PF_W != 0 {
            page_flags |= WRITABLE;
        }
        if flags & PF_X == 0 {
            page_flags |= NO_EXECUTE;
        }
        let data = &image[offset..offset + filesz];
        let mut page = align_down(vaddr, PAGE_SIZE);
        while page < align_up(end, PAGE_SIZE) {
            if space.flags_of(page).is_some() {
                return Err("segments overlap");
            }
            let frame = frames::alloc().ok_or("out of memory")?;
            // Copy the part of the file that lands in this page.
            let copy_start = page.max(vaddr);
            let copy_end = (page + PAGE_SIZE).min(vaddr + filesz as u64);
            if copy_start < copy_end {
                let src = &data[(copy_start - vaddr) as usize..(copy_end - vaddr) as usize];
                // SAFETY: the frame is freshly allocated and ours.
                unsafe {
                    let dst = phys_to_virt::<u8>(frame).add((copy_start - page) as usize);
                    core::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
                }
            }
            space.map_4k(page, frame, page_flags);
            page += PAGE_SIZE;
        }
    }
    if !entry_ok {
        return Err("entry point is not in executable code");
    }
    Ok(entry)
}
