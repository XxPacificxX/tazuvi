//! Kernel self-tests, run on every boot in test mode.
//!
//! Each test checks a security property for real on the running machine,
//! for example by actually trying to write to kernel code and confirming the
//! CPU blocks it.

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::interrupts::{BREAKPOINTS, can_execute, can_write};
use crate::memory::paging::AddressSpace;
use crate::memory::{frames, phys_to_virt};
use crate::{console, kprint, kprintln};

static RUNNING: AtomicBool = AtomicBool::new(false);
static EXPECT_STACK_OVERFLOW: AtomicBool = AtomicBool::new(false);

/// A kernel variable (lives in .data). Writable, never executable.
static DATA_BYTE: AtomicU8 = AtomicU8::new(0xC3); // 0xC3 = `ret`

pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

pub fn expecting_stack_overflow() -> bool {
    EXPECT_STACK_OVERFLOW.load(Ordering::Relaxed)
}

/// Ends a test run: prints the verdict and exits QEMU.
pub fn finish(passed: bool) -> ! {
    kprintln!(
        "{}",
        if passed {
            "self-tests passed"
        } else {
            "SELF-TESTS FAILED"
        }
    );
    crate::exit_qemu(if passed { 0x10 } else { 0x11 });
    crate::cpu::halt_forever();
}

pub struct KernelLayout {
    pub text: u64,
    pub rodata: u64,
    pub text_phys: u64,
    pub stack_guard: u64,
    /// Where the bootloader's direct map of physical memory was.
    pub boot_map: u64,
}

pub fn check(name: &str, ok: bool) -> bool {
    kprint!("  {:<52}", name);
    crate::set_color(if ok { console::GOOD } else { console::WARN });
    kprintln!("{}", if ok { "pass" } else { "FAIL" });
    crate::set_color(console::TEXT);
    ok
}

/// Runs every test and returns true if all passed.
pub fn run(space: &AddressSpace, layout: &KernelLayout) -> bool {
    RUNNING.store(true, Ordering::Relaxed);
    kprintln!("Self-tests:");
    let mut all = true;

    let before = BREAKPOINTS.load(Ordering::Relaxed);
    // SAFETY: int3 traps into our breakpoint handler, which returns.
    unsafe { core::arch::asm!("int3") };
    all &= check(
        "Crash handler catches a breakpoint and resumes",
        BREAKPOINTS.load(Ordering::Relaxed) == before + 1,
    );

    all &= check("Frames are zeroed before reuse", frames_are_zeroed());

    // SAFETY: reading the first byte of our own code and constants.
    let text_byte = unsafe { (layout.text as *const u8).read_volatile() };
    let rodata_byte = unsafe { (layout.rodata as *const u8).read_volatile() };
    all &= check(
        "Kernel code cannot be modified",
        !can_write(layout.text as *mut u8, text_byte),
    );
    all &= check(
        "Kernel constants cannot be modified",
        !can_write(layout.rodata as *mut u8, rodata_byte),
    );
    all &= check(
        "Kernel code cannot be patched via physical memory",
        !can_write(phys_to_virt::<u8>(layout.text_phys), text_byte),
    );
    all &= check(
        "Kernel variables can be written",
        can_write(DATA_BYTE.as_ptr(), 0xC3),
    );
    all &= check(
        "Kernel variables cannot run as code",
        !can_execute(DATA_BYTE.as_ptr()),
    );
    all &= check(
        "Free memory cannot run as code",
        free_memory_not_executable(),
    );
    all &= check(
        "Bootloader's memory map is switched off",
        space.flags_of(layout.boot_map + layout.text_phys).is_none()
            && !can_write((layout.boot_map + layout.text_phys) as *mut u8, text_byte),
    );
    all &= check(
        "Kernel stack has an unmapped guard page",
        space.flags_of(layout.stack_guard).is_none(),
    );

    RUNNING.store(false, Ordering::Relaxed);
    all
}

fn frames_are_zeroed() -> bool {
    let Some(a) = frames::alloc() else {
        return false;
    };
    // SAFETY: we own frame `a`.
    unsafe { phys_to_virt::<u64>(a).write_volatile(0xDEAD_BEEF) };
    // SAFETY: `a` is ours and no longer used.
    unsafe { frames::free(a) };
    let Some(b) = frames::alloc() else {
        return false;
    };
    // SAFETY: we own frame `b`.
    let first = unsafe { phys_to_virt::<u64>(b).read_volatile() };
    let other = frames::alloc();
    let ok = b == a && first == 0 && other.is_some_and(|c| c != b);
    // SAFETY: both frames are ours and unused.
    unsafe {
        frames::free(b);
        if let Some(c) = other {
            frames::free(c);
        }
    }
    ok
}

fn free_memory_not_executable() -> bool {
    let Some(frame) = frames::alloc() else {
        return false;
    };
    let ptr = phys_to_virt::<u8>(frame);
    // SAFETY: we own the frame.
    unsafe { ptr.write_volatile(0xC3) };
    let blocked = !can_execute(ptr);
    // SAFETY: the frame is ours and unused.
    unsafe { frames::free(frame) };
    blocked
}

/// Recurses until the stack runs into its guard page. The double fault
/// handler sees that this was expected and ends the test run.
pub fn overflow_stack() -> ! {
    EXPECT_STACK_OVERFLOW.store(true, Ordering::Relaxed);
    RUNNING.store(true, Ordering::Relaxed);
    kprintln!("Overflowing the kernel stack on purpose...");
    recurse(0);
    finish(false);
}

#[inline(never)]
#[allow(unconditional_recursion)]
fn recurse(depth: u64) -> u64 {
    let buffer = [depth; 64];
    core::hint::black_box(&buffer);
    recurse(depth + 1) + buffer[0]
}
