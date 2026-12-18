//! The kernel entry point.
//!
//! Step 1 of the roadmap: boot on a real x86_64 machine (or QEMU) through the
//! Limine bootloader, switch on the CPU's security features, and report what
//! hardware we found on the screen and the serial port.

#![no_std]
#![no_main]
#![deny(unsafe_op_in_unsafe_fn)]

mod apic;
mod console;
mod cpu;
mod elf;
mod gdt;
mod interrupts;
mod memory;
mod process;
mod selftest;
mod serial;
mod sync;
mod syscall;

use core::fmt::Write;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use console::Console;
use limine::memmap::{
    MEMMAP_ACPI_NVS, MEMMAP_ACPI_RECLAIMABLE, MEMMAP_BOOTLOADER_RECLAIMABLE,
    MEMMAP_EXECUTABLE_AND_MODULES, MEMMAP_FRAMEBUFFER, MEMMAP_USABLE,
};
use limine::request::{
    BootloaderInfoRequest, ExecutableAddressRequest, ExecutableCmdlineRequest, FramebufferRequest,
    HhdmRequest, MemmapRequest,
};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use memory::paging::{self, AddressSpace, NO_EXECUTE, PAT_4K, WRITABLE, WRITE_THROUGH};
use memory::{PAGE_SIZE, frames};
use serial::Serial;
use sync::SpinLock;

/// The operating system's name, shown at boot.
pub const OS_NAME: &str = "Tazuvi";
pub const OS_VERSION: &str = env!("CARGO_PKG_VERSION");

// ---- Requests to the Limine bootloader -------------------------------------

#[used]
#[unsafe(link_section = ".limine_requests_start")]
static REQUESTS_START: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static BASE_REVISION: BaseRevision = BaseRevision::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static FRAMEBUFFER: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static MEMORY_MAP: MemmapRequest = MemmapRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static BOOTLOADER_INFO: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static CMDLINE: ExecutableCmdlineRequest = ExecutableCmdlineRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static HHDM: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static KERNEL_ADDRESS: ExecutableAddressRequest = ExecutableAddressRequest::new();

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static REQUESTS_END: RequestsEndMarker = RequestsEndMarker::new();

// ---- Output ----------------------------------------------------------------

static SERIAL: SpinLock<Serial> = SpinLock::new(Serial::new());
static CONSOLE: SpinLock<Console> = SpinLock::new(Console::empty());

#[doc(hidden)]
pub fn _print(args: core::fmt::Arguments) {
    let _ = SERIAL.lock().write_fmt(args);
    let _ = CONSOLE.lock().write_fmt(args);
}

/// Prints to both the serial port and the screen.
#[macro_export]
macro_rules! kprint {
    ($($arg:tt)*) => { $crate::_print(format_args!($($arg)*)) };
}

/// Prints a line to both the serial port and the screen.
#[macro_export]
macro_rules! kprintln {
    () => { $crate::kprint!("\n") };
    ($($arg:tt)*) => { $crate::kprint!("{}\n", format_args!($($arg)*)) };
}

pub fn set_color(color: u32) {
    CONSOLE.lock().set_color(color);
}

fn status(label: &str, on: bool) {
    kprint!("  {:<34}", label);
    set_color(if on { console::GOOD } else { console::WARN });
    kprintln!("{}", if on { "on" } else { "not supported" });
    set_color(console::TEXT);
}

// ---- Memory layout ---------------------------------------------------------

unsafe extern "C" {
    static __kernel_start: u8;
    static __requests_start: u8;
    static __text_start: u8;
    static __text_end: u8;
    static __rodata_start: u8;
    static __rodata_end: u8;
    static __data_start: u8;
    static __kernel_end: u8;
}

fn symbol(s: &u8) -> u64 {
    s as *const u8 as u64
}

/// The main kernel stack lives here, with an unmapped guard page below it.
const KERNEL_STACK_GUARD: u64 = 0xFFFF_FF00_0000_0000;
const KERNEL_STACK_PAGES: u64 = 16; // 64 KiB
/// A separate stack used only to report double faults.
const DOUBLE_FAULT_STACK_GUARD: u64 = 0xFFFF_FF00_0010_0000;
const DOUBLE_FAULT_STACK_PAGES: u64 = 4; // 16 KiB
/// The stack the CPU switches to when a user program enters the kernel.
const TRAP_STACK_GUARD: u64 = 0xFFFF_FF00_0020_0000;
const TRAP_STACK_PAGES: u64 = 16; // 64 KiB

static TRAP_STACK_TOP: AtomicU64 = AtomicU64::new(0);
static TEST_MODE: AtomicBool = AtomicBool::new(false);

// User programs built by build.rs and shipped inside the kernel for now.
static ECHO: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/echo"));
static PINGER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/pinger"));
static INTRUDER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/intruder"));
static SPINNER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/spinner"));
static KEEPER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/keeper"));
static GUEST: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/guest"));

/// Temporary emergency stack used until our own page tables are live.
static mut EARLY_FAULT_STACK: [u8; 16384] = [0; 16384];

static KERNEL_SPACE: SpinLock<Option<AddressSpace>> = SpinLock::new(None);

/// Builds the kernel's page tables with strict permissions and switches to
/// them. Returns the new kernel stack top and the double-fault stack top.
fn setup_memory() -> (u64, u64) {
    let hhdm = HHDM
        .response()
        .expect("bootloader gave no direct map")
        .offset;
    memory::set_hhdm(hhdm);
    let memmap = MEMORY_MAP
        .response()
        .expect("bootloader gave no memory map");
    let kernel = KERNEL_ADDRESS
        .response()
        .expect("bootloader gave no kernel address");

    for entry in memmap.entries() {
        if entry.type_ == MEMMAP_USABLE {
            frames::add_region(entry.base, entry.length);
        }
    }

    let mut space = AddressSpace::new().expect("out of memory");

    // 1. The kernel image, section by section.
    let to_phys = |virt: u64| virt - kernel.virtual_base + kernel.physical_base;
    // SAFETY: these are linker-defined symbols; we only take their addresses.
    let (requests, text, text_end, rodata, rodata_end, data, end) = unsafe {
        (
            symbol(&__requests_start),
            symbol(&__text_start),
            symbol(&__text_end),
            symbol(&__rodata_start),
            symbol(&__rodata_end),
            symbol(&__data_start),
            symbol(&__kernel_end),
        )
    };
    let sections = [
        (requests, text, NO_EXECUTE),       // boot requests: read only
        (text, text_end, 0),                // code: read + execute
        (rodata, rodata_end, NO_EXECUTE),   // constants: read only
        (data, end, WRITABLE | NO_EXECUTE), // variables: read + write
    ];
    for (start, stop, flags) in sections {
        let (start, stop) = paging::page_range(start, stop);
        space.map_range(start, to_phys(start), stop - start, flags, false);
    }

    // 2. The direct map of physical memory: never executable.
    for entry in memmap.entries() {
        let (base, stop) = paging::page_range(entry.base, entry.base + entry.length);
        let flags = match entry.type_ {
            MEMMAP_USABLE
            | MEMMAP_BOOTLOADER_RECLAIMABLE
            | MEMMAP_ACPI_RECLAIMABLE
            | MEMMAP_ACPI_NVS => WRITABLE | NO_EXECUTE,
            // The kernel's own physical pages: read only through this alias.
            MEMMAP_EXECUTABLE_AND_MODULES => NO_EXECUTE,
            MEMMAP_FRAMEBUFFER => WRITABLE | NO_EXECUTE | WRITE_THROUGH | PAT_4K,
            _ => continue,
        };
        let huge = entry.type_ != MEMMAP_FRAMEBUFFER;
        space.map_range(hhdm + base, base, stop - base, flags, huge);
    }

    // 3. Stacks with guard pages, in a region the randomized direct map
    //    must never reach.
    let highest = memmap
        .entries()
        .iter()
        .map(|e| e.base + e.length)
        .max()
        .unwrap_or(0);
    assert!(
        hhdm + highest <= KERNEL_STACK_GUARD,
        "direct map overlaps the kernel stack region"
    );
    let stack_top = paging::map_stack(&mut space, KERNEL_STACK_GUARD, KERNEL_STACK_PAGES);
    let fault_top = paging::map_stack(
        &mut space,
        DOUBLE_FAULT_STACK_GUARD,
        DOUBLE_FAULT_STACK_PAGES,
    );
    let trap_top = paging::map_stack(&mut space, TRAP_STACK_GUARD, TRAP_STACK_PAGES);

    // 4. The local APIC's registers (timer), uncached and never executable.
    space.map_4k(
        apic::MMIO_VIRT,
        apic::mmio_phys(),
        WRITABLE | NO_EXECUTE | paging::CACHE_DISABLE | WRITE_THROUGH,
    );
    TRAP_STACK_TOP.store(trap_top, Ordering::Relaxed);

    // SAFETY: the new tables map the kernel image, all RAM the kernel uses
    // (including the current boot stack, which is in bootloader memory) and
    // the framebuffer.
    unsafe {
        space.activate();
    }
    *KERNEL_SPACE.lock() = Some(space);
    (stack_top, fault_top)
}

/// Switches back to the kernel's own page tables.
pub fn activate_kernel_space() {
    // SAFETY: the kernel tables map everything the kernel uses.
    unsafe { KERNEL_SPACE.lock().as_ref().unwrap().activate() };
}

// ---- Entry point -----------------------------------------------------------

/// Limine jumps here after loading the kernel.
#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    SERIAL.lock().init();

    if !BASE_REVISION.is_supported() {
        let _ = writeln!(
            SERIAL.lock(),
            "error: bootloader does not support the boot protocol we need"
        );
        cpu::halt_forever();
    }

    // Only 32-bit-per-pixel screens are supported for now. Anything else just
    // gets serial output.
    let framebuffer = FRAMEBUFFER
        .response()
        .and_then(|r| r.framebuffers().first().copied())
        .filter(|fb| fb.bpp == 32);
    if let Some(fb) = framebuffer {
        // SAFETY: Limine maps the framebuffer and reports its true size.
        unsafe {
            CONSOLE.lock().init(
                fb.address() as *mut u32,
                fb.width as usize,
                fb.height as usize,
                fb.pitch as usize,
            );
        }
    }

    set_color(console::ACCENT);
    kprintln!("{OS_NAME} v{OS_VERSION}");
    set_color(console::TEXT);
    kprintln!("Open source, security-first operating system");
    kprintln!();

    // Catch crashes from here on.
    let early_top = (&raw const EARLY_FAULT_STACK) as u64 + 16384;
    gdt::init(early_top);
    interrupts::init();

    if let Some(info) = BOOTLOADER_INFO.response() {
        kprintln!("Booted by {} {}", info.name(), info.version());
    }

    if let (Some(kernel), Some(hhdm)) = (KERNEL_ADDRESS.response(), HHDM.response()) {
        kprintln!(
            "Kernel loaded at {:#x}, memory map at {:#x}",
            kernel.virtual_base,
            hhdm.offset
        );
    }

    let (stack_top, fault_top) = setup_memory();
    gdt::set_double_fault_stack(fault_top);

    // SAFETY: switch to the guarded kernel stack and never come back.
    unsafe {
        core::arch::asm!(
            "mov rsp, {stack}",
            "xor ebp, ebp",
            "call {next}",
            "ud2",
            stack = in(reg) stack_top,
            next = sym kmain_on_kernel_stack,
            options(noreturn),
        );
    }
}

/// The rest of boot, running on the kernel's own guarded stack.
extern "C" fn kmain_on_kernel_stack() -> ! {
    let (total, used) = frames::stats();
    kprintln!(
        "Memory: {} MiB free, {} KiB used by the kernel",
        (total - used) * PAGE_SIZE / (1024 * 1024),
        used * PAGE_SIZE / 1024
    );
    kprintln!();

    kprintln!("Hardware protections:");
    let p = cpu::enable_protections();
    status("Never-execute data pages (NX)", p.nx);
    status("Read-only memory enforced (WP)", p.write_protect);
    status("Block kernel running user code", p.smep);
    status("Block kernel reading user data", p.smap);
    status("Hide CPU tables from apps (UMIP)", p.umip);
    kprintln!();

    let cmdline = CMDLINE.response().map(|r| r.cmdline()).unwrap_or("");
    let has = |flag: &str| cmdline.split_whitespace().any(|arg| arg == flag);

    if has("test-exit") {
        let space_guard = KERNEL_SPACE.lock();
        let space = space_guard.as_ref().unwrap();
        let kernel = KERNEL_ADDRESS.response().unwrap();
        // SAFETY: linker symbols; we only take their addresses.
        let (text, rodata) = unsafe { (symbol(&__text_start), symbol(&__rodata_start)) };
        let layout = selftest::KernelLayout {
            text,
            rodata,
            text_phys: text - kernel.virtual_base + kernel.physical_base,
            stack_guard: KERNEL_STACK_GUARD,
        };
        let passed = selftest::run(space, &layout);
        drop(space_guard);
        kprintln!();
        if !passed {
            selftest::finish(false);
        }
        if has("test-stack-overflow") {
            selftest::overflow_stack();
        }
    }

    TEST_MODE.store(has("test-exit"), Ordering::Relaxed);
    start_programs();
}

/// Message endpoints for the demo services.
const ECHO_ENDPOINT: u8 = 0;
const KEEPER_ENDPOINT: u8 = 1;
const ECHO_RX: process::Capability = process::Capability::Endpoint {
    id: ECHO_ENDPOINT,
    rights: process::RECEIVE,
};
const ECHO_TX: process::Capability = process::Capability::Endpoint {
    id: ECHO_ENDPOINT,
    rights: process::SEND,
};
const KEEPER_RX: process::Capability = process::Capability::Endpoint {
    id: KEEPER_ENDPOINT,
    rights: process::RECEIVE,
};
const KEEPER_TX: process::Capability = process::Capability::Endpoint {
    id: KEEPER_ENDPOINT,
    rights: process::SEND,
};
/// CPU time limit for the spinner demo, in timer ticks.
const SPINNER_TICKS: u64 = 25;

/// A program to start: name, ELF image, and the capabilities it gets.
type Program = (
    &'static str,
    &'static [u8],
    &'static [(usize, process::Capability)],
    Option<u64>,
);

/// Starts the first user programs, each with only the capabilities it needs.
fn start_programs() -> ! {
    use process::Capability;
    let trap_top = TRAP_STACK_TOP.load(Ordering::Relaxed);
    gdt::set_kernel_entry_stack(trap_top);
    syscall::init(trap_top);

    kprintln!("Starting programs:");
    {
        let space = KERNEL_SPACE.lock();
        let kernel = space.as_ref().unwrap();
        let programs: [Program; 6] = [
            (
                "spinner",
                SPINNER,
                &[(0, Capability::Log)],
                Some(SPINNER_TICKS),
            ),
            ("echo", ECHO, &[(0, Capability::Log), (1, ECHO_RX)], None),
            (
                "pinger",
                PINGER,
                &[(0, Capability::Log), (1, ECHO_TX)],
                None,
            ),
            ("intruder", INTRUDER, &[], None),
            (
                "keeper",
                KEEPER,
                &[(0, Capability::Log), (1, KEEPER_RX), (2, Capability::Log)],
                None,
            ),
            ("guest", GUEST, &[(1, KEEPER_TX)], None),
        ];
        for (name, image, caps, ticks) in programs {
            if let Err(why) = process::spawn(name, image, caps, ticks, kernel) {
                kprintln!("[kernel] could not start {name}: {why}");
            }
        }
    }
    apic::init();
    process::start();
}

/// Called once no user program can run any more.
pub fn after_programs(outcomes: &[Option<process::Outcome>]) -> ! {
    use process::State;
    activate_kernel_space();
    kprintln!();
    let test = TEST_MODE.load(Ordering::Relaxed);
    if test {
        let find = |name: &str| outcomes.iter().flatten().find(|o| o.name == name).copied();
        let state = |name: &str| find(name).map(|o| o.state);
        let ended = |name: &str| find(name).map_or(0, |o| o.ended);
        kprintln!("Isolation tests:");
        let mut all = true;
        all &= selftest::check(
            "Programs exchanged messages through the kernel",
            state("pinger") == Some(State::Exited(0)),
        );
        all &= selftest::check(
            "Service is idle, waiting for its next request",
            matches!(state("echo"), Some(State::Receiving { .. })),
        );
        all &= selftest::check(
            "All 6 forbidden requests were refused and logged",
            process::DENIALS.load(Ordering::Relaxed) == 6,
        );
        all &= selftest::check(
            "Attack on kernel memory stopped only the attacker",
            state("intruder") == Some(State::Killed),
        );
        all &= selftest::check(
            "Timer took the CPU back from a busy program",
            process::PREEMPTIONS.load(Ordering::Relaxed) > 0 && ended("pinger") < ended("spinner"),
        );
        all &= selftest::check(
            "Busy program was stopped at its CPU time limit",
            state("spinner") == Some(State::TimedOut),
        );
        all &= selftest::check(
            "Permission was lent, used, then taken back",
            state("guest") == Some(State::Exited(0)),
        );
        kprintln!();
        if !all {
            selftest::finish(false);
        }
    }

    // Automated tests look for this exact line on the serial port.
    kprintln!("boot ok");
    if test {
        selftest::finish(true);
    }
    cpu::halt_forever();
}

/// Ends a QEMU test run through the `isa-debug-exit` device.
/// QEMU exits with status `(code << 1) | 1`, so 0x10 becomes 33.
pub fn exit_qemu(code: u8) {
    // SAFETY: port 0xF4 is only wired to the debug-exit device in test runs.
    unsafe { cpu::outb(0xF4, code) };
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    // Use try_lock so a panic while printing can never hang the machine.
    if let Some(mut serial) = SERIAL.try_lock() {
        let _ = writeln!(serial, "\nKERNEL PANIC: {info}");
    }
    if let Some(mut console) = CONSOLE.try_lock() {
        console.set_color(console::WARN);
        let _ = writeln!(console, "\nKERNEL PANIC: {info}");
    }
    cpu::halt_forever();
}
