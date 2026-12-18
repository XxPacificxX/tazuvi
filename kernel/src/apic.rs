//! The local APIC timer: a regular tick that lets the kernel take the CPU
//! back from any program, so a busy or hostile program can't freeze the
//! system.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub const TIMER_VECTOR: u8 = 32;
pub const SPURIOUS_VECTOR: u8 = 0xFF;

/// Virtual address where the APIC's registers are mapped (uncached).
pub const MMIO_VIRT: u64 = 0xFFFF_FF00_0030_0000;

const APIC_BASE_MSR: u32 = 0x1B;
const X2APIC_ENABLED: u64 = 1 << 10;

const REG_EOI: u32 = 0xB0;
const REG_SPURIOUS: u32 = 0xF0;
const REG_LVT_TIMER: u32 = 0x320;
const REG_TIMER_INITIAL: u32 = 0x380;
const REG_TIMER_DIVIDE: u32 = 0x3E0;

/// Timer ticks since the timer started.
pub static TICKS: AtomicU64 = AtomicU64::new(0);
static X2APIC: AtomicBool = AtomicBool::new(false);

unsafe fn rdmsr(msr: u32) -> u64 {
    let (low, high): (u32, u32);
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags))
    };
    ((high as u64) << 32) | low as u64
}

unsafe fn wrmsr(msr: u32, value: u64) {
    unsafe {
        asm!("wrmsr", in("ecx") msr, in("eax") value as u32, in("edx") (value >> 32) as u32, options(nostack, preserves_flags))
    };
}

/// Physical address of the APIC registers, for the page tables.
pub fn mmio_phys() -> u64 {
    // SAFETY: reading the APIC base MSR has no side effects.
    unsafe { rdmsr(APIC_BASE_MSR) & 0x000F_FFFF_FFFF_F000 }
}

fn write(reg: u32, value: u32) {
    // SAFETY: `reg` is a valid APIC register. In x2APIC mode registers are
    // MSRs; otherwise they are uncached memory mapped at MMIO_VIRT.
    unsafe {
        if X2APIC.load(Ordering::Relaxed) {
            wrmsr(0x800 + (reg >> 4), value as u64);
        } else {
            ((MMIO_VIRT + reg as u64) as *mut u32).write_volatile(value);
        }
    }
}

/// Enables the APIC and starts a periodic timer.
pub fn init() {
    // SAFETY: reading the APIC base MSR has no side effects.
    let x2 = unsafe { rdmsr(APIC_BASE_MSR) } & X2APIC_ENABLED != 0;
    X2APIC.store(x2, Ordering::Relaxed);
    write(REG_SPURIOUS, 0x100 | SPURIOUS_VECTOR as u32); // software enable
    write(REG_TIMER_DIVIDE, 0x3); // divide the bus clock by 16
    write(REG_LVT_TIMER, TIMER_VECTOR as u32 | (1 << 17)); // periodic mode
    write(REG_TIMER_INITIAL, 1_000_000);
}

/// Tells the APIC the current interrupt has been handled.
pub fn end_of_interrupt() {
    write(REG_EOI, 0);
}
