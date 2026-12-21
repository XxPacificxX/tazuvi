//! The local APIC timer: a regular tick that lets the kernel take the CPU
//! back from any program, so a busy or hostile program can't freeze the
//! system.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::cpu::{inb, outb};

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
const REG_TIMER_CURRENT: u32 = 0x390;
const REG_TIMER_DIVIDE: u32 = 0x3E0;

/// Timer ticks since the timer started.
pub static TICKS: AtomicU64 = AtomicU64::new(0);
/// How often the timer fires.
pub const TICKS_PER_SECOND: u64 = 100;
/// APIC timer counts in one tick, measured at boot. 0 means the
/// measurement failed and a fixed guess is in use.
pub static COUNTS_PER_TICK: AtomicU32 = AtomicU32::new(0);
/// Used when the timer can't be measured; roughly 100 Hz in QEMU.
const FALLBACK_COUNTS: u32 = 1_000_000;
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

fn read(reg: u32) -> u32 {
    // SAFETY: as for `write`.
    unsafe {
        if X2APIC.load(Ordering::Relaxed) {
            rdmsr(0x800 + (reg >> 4)) as u32
        } else {
            ((MMIO_VIRT + reg as u64) as *const u32).read_volatile()
        }
    }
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

/// Enables the APIC, measures its timer against the PC's fixed-rate timer
/// chip, and starts a periodic tick at `TICKS_PER_SECOND`.
pub fn init() {
    // SAFETY: reading the APIC base MSR has no side effects.
    let x2 = unsafe { rdmsr(APIC_BASE_MSR) } & X2APIC_ENABLED != 0;
    X2APIC.store(x2, Ordering::Relaxed);
    // Mask the old 8259 interrupt controllers so a key press can't arrive
    // on a vector the CPU uses for exceptions. Keys are polled instead.
    // SAFETY: writing the 8259 mask registers only masks interrupts.
    unsafe {
        outb(0x21, 0xFF);
        outb(0xA1, 0xFF);
    }
    write(REG_SPURIOUS, 0x100 | SPURIOUS_VECTOR as u32); // software enable
    write(REG_TIMER_DIVIDE, 0x3); // divide the bus clock by 16

    let counts = calibrate();
    COUNTS_PER_TICK.store(counts.unwrap_or(0), Ordering::Relaxed);
    write(REG_LVT_TIMER, TIMER_VECTOR as u32 | (1 << 17)); // periodic mode
    write(REG_TIMER_INITIAL, counts.unwrap_or(FALLBACK_COUNTS));
}

/// The PIT (the PC's 8254 timer chip) counts at a fixed 1.193182 MHz.
const PIT_HZ: u64 = 1_193_182;

/// Counts how far the APIC timer runs during one tick's worth of time on
/// the PIT. Uses PIT channel 2, whose output can be read on port 0x61.
fn calibrate() -> Option<u32> {
    let pit_counts = (PIT_HZ / TICKS_PER_SECOND) as u16;
    // SAFETY: ports 0x42, 0x43 and 0x61 belong to the PIT and the speaker
    // gate, which nothing else uses. The speaker itself stays off.
    let elapsed = unsafe {
        let gate = inb(0x61) & !0x03; // gate low, speaker off
        outb(0x61, gate);
        outb(0x43, 0b1011_0000); // channel 2, low then high byte, mode 0
        outb(0x42, pit_counts as u8);
        outb(0x42, (pit_counts >> 8) as u8);

        write(REG_LVT_TIMER, 1 << 16); // masked: count without interrupting
        write(REG_TIMER_INITIAL, u32::MAX);
        outb(0x61, gate | 0x01); // gate high: the PIT starts counting down

        // Output goes high when the PIT reaches zero. Give up after a few
        // hundred million reads in case there is no PIT.
        let mut spins = 0u32;
        while inb(0x61) & 0x20 == 0 {
            spins += 1;
            if spins == 400_000_000 {
                break;
            }
        }
        let current = read(REG_TIMER_CURRENT);
        write(REG_TIMER_INITIAL, 0);
        outb(0x61, gate);
        if spins == 400_000_000 {
            return None;
        }
        u32::MAX - current
    };
    // Anything outside 1,000 to 1,000,000,000 counts per tick is a bad reading.
    (1_000..1_000_000_000).contains(&elapsed).then_some(elapsed)
}

/// Milliseconds since the timer started.
pub fn uptime_ms() -> u64 {
    TICKS.load(Ordering::Relaxed) * 1000 / TICKS_PER_SECOND
}

/// Tells the APIC the current interrupt has been handled.
pub fn end_of_interrupt() {
    write(REG_EOI, 0);
}
