//! Low-level CPU helpers: port I/O, halting, and hardware security features.

use core::arch::asm;
use core::arch::x86_64::__cpuid_count;

/// Writes one byte to an I/O port.
///
/// # Safety
/// Writing to the wrong port can reconfigure hardware.
pub unsafe fn outb(port: u16, value: u8) {
    unsafe {
        asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags))
    };
}

/// Reads one byte from an I/O port.
///
/// # Safety
/// Reading some ports has side effects on the device.
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        asm!("in al, dx", out("al") value, in("dx") port, options(nomem, nostack, preserves_flags))
    };
    value
}

/// A random 64-bit number from the CPU's hardware generator (RDRAND). On
/// CPUs without one, falls back to a weaker number mixed from the
/// time-stamp counter.
pub fn random_u64() -> u64 {
    if __cpuid_count(1, 0).ecx & (1 << 30) != 0 {
        for _ in 0..32 {
            let (value, ok): (u64, u8);
            // SAFETY: RDRAND exists (checked above) and only writes registers.
            unsafe {
                asm!("rdrand {v}", "setc {ok}", v = out(reg) value, ok = out(reg_byte) ok, options(nomem, nostack))
            };
            if ok != 0 {
                return value;
            }
        }
    }
    // SAFETY: RDTSC only reads the time-stamp counter.
    let mut z = unsafe { core::arch::x86_64::_rdtsc() }.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Drops every cached address translation, including "global" ones that
/// survive a page table switch, by turning global pages off and on.
pub fn flush_global_tlb() {
    const PGE: u64 = 1 << 7;
    // SAFETY: toggling CR4.PGE only flushes the TLB; no other state changes.
    unsafe {
        let cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        if cr4 & PGE != 0 {
            asm!("mov cr4, {}", in(reg) cr4 & !PGE, options(nostack, preserves_flags));
            asm!("mov cr4, {}", in(reg) cr4, options(nostack, preserves_flags));
        }
    }
}

/// Stops the CPU forever.
pub fn halt_forever() -> ! {
    loop {
        // SAFETY: disabling interrupts and halting has no memory effects.
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

/// Which hardware protections were switched on at boot.
pub struct Protections {
    /// Kernel may not write to read-only pages (CR0.WP).
    pub write_protect: bool,
    /// Kernel may not execute code from user pages (CR4.SMEP).
    pub smep: bool,
    /// Kernel may not read or write user pages by accident (CR4.SMAP).
    pub smap: bool,
    /// User programs may not read sensitive CPU tables (CR4.UMIP).
    pub umip: bool,
    /// Pages can be marked never-execute (EFER.NXE).
    pub nx: bool,
}

const CR0_WP: u64 = 1 << 16;
const CR4_UMIP: u64 = 1 << 11;
const CR4_SMEP: u64 = 1 << 20;
const CR4_SMAP: u64 = 1 << 21;
const EFER_MSR: u32 = 0xC000_0080;
const EFER_NXE: u64 = 1 << 11;

/// Turns on every CPU security feature this processor supports.
pub fn enable_protections() -> Protections {
    // CPUID leaf 7 lists the extended features.
    let leaf7 = __cpuid_count(7, 0);
    let has_smep = leaf7.ebx & (1 << 7) != 0;
    let has_smap = leaf7.ebx & (1 << 20) != 0;
    let has_umip = leaf7.ecx & (1 << 2) != 0;

    // SAFETY: we only set bits for features the CPU reports, and the kernel
    // does not touch user memory yet, so SMEP and SMAP cannot fault.
    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 |= CR0_WP;
        asm!("mov cr0, {}", in(reg) cr0, options(nostack, preserves_flags));

        let mut cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        if has_smep {
            cr4 |= CR4_SMEP;
        }
        if has_smap {
            cr4 |= CR4_SMAP;
        }
        if has_umip {
            cr4 |= CR4_UMIP;
        }
        asm!("mov cr4, {}", in(reg) cr4, options(nostack, preserves_flags));
    }

    // SAFETY: reading the EFER MSR has no side effects.
    let efer = unsafe { rdmsr(EFER_MSR) };

    // Read the registers back so we report what is really on.
    let (cr0, cr4): (u64, u64);
    // SAFETY: reading control registers has no side effects.
    unsafe {
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
    }

    Protections {
        write_protect: cr0 & CR0_WP != 0,
        smep: cr4 & CR4_SMEP != 0,
        smap: cr4 & CR4_SMAP != 0,
        umip: cr4 & CR4_UMIP != 0,
        nx: efer & EFER_NXE != 0,
    }
}

unsafe fn rdmsr(msr: u32) -> u64 {
    let (low, high): (u32, u32);
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags))
    };
    ((high as u64) << 32) | low as u64
}
