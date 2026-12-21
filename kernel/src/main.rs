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
mod input;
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
/// Set once the demo programs are done and the shell has been started.
static SHELL_STARTED: AtomicBool = AtomicBool::new(false);

/// Where the kernel's own direct map of physical memory starts. Chosen at
/// random on every boot, so an attacker can't guess where any physical
/// page is visible to the kernel.
static DIRECT_MAP: AtomicU64 = AtomicU64::new(0);
/// Where the bootloader's direct map was, for the self-tests.
static BOOT_MAP: AtomicU64 = AtomicU64::new(0);
/// The lowest address the direct map may start at: the start of the
/// kernel half of the address space.
const DIRECT_MAP_LOWEST: u64 = 0xFFFF_8000_0000_0000;
const GIB: u64 = 1 << 30;

/// Facts copied out of the bootloader's memory before its direct map is
/// switched off: boot flags from the command line, and where the kernel's
/// code sits in physical memory.
static BOOT_FLAGS: AtomicU64 = AtomicU64::new(0);
static KERNEL_PHYS_OFFSET: AtomicU64 = AtomicU64::new(0);
const FLAG_TEST_EXIT: u64 = 1 << 0;
const FLAG_TEST_STACK_OVERFLOW: u64 = 1 << 1;
const FLAG_TEST_SHELL: u64 = 1 << 2;

fn boot_flag(flag: u64) -> bool {
    BOOT_FLAGS.load(Ordering::Relaxed) & flag != 0
}

fn save_boot_facts() {
    let cmdline = CMDLINE.response().map(|r| r.cmdline()).unwrap_or("");
    let mut flags = 0;
    for arg in cmdline.split_whitespace() {
        flags |= match arg {
            "test-exit" => FLAG_TEST_EXIT,
            "test-stack-overflow" => FLAG_TEST_STACK_OVERFLOW,
            "test-shell" => FLAG_TEST_SHELL,
            _ => 0,
        };
    }
    BOOT_FLAGS.store(flags, Ordering::Relaxed);
    if let Some(kernel) = KERNEL_ADDRESS.response() {
        KERNEL_PHYS_OFFSET.store(
            kernel.virtual_base.wrapping_sub(kernel.physical_base),
            Ordering::Relaxed,
        );
    }
}

/// Picks a random, 1 GiB aligned start for a direct map of `size` bytes.
/// It ends below the kernel stacks and shares no top-level page table
/// entry with the bootloader's direct map at `boot`, so nothing from the
/// bootloader's layout carries over.
fn random_direct_map_base(boot: u64, size: u64) -> u64 {
    let size = memory::align_up(size.max(1), GIB);
    let slots = (KERNEL_STACK_GUARD - DIRECT_MAP_LOWEST - size) / GIB + 1;
    let top_level = |address: u64| (address >> 39) & 511;
    for _ in 0..64 {
        let base = DIRECT_MAP_LOWEST + (cpu::random_u64() % slots) * GIB;
        let clash = top_level(base) <= top_level(boot + size - 1)
            && top_level(boot) <= top_level(base + size - 1);
        if !clash {
            return base;
        }
    }
    panic!("no room for a randomized direct map");
}

// User programs built by build.rs and shipped inside the kernel for now.
static ECHO: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/echo"));
static PINGER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/pinger"));
static INTRUDER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/intruder"));
static SPINNER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/spinner"));
static KEEPER: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/keeper"));
static GUEST: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/guest"));
static SHELL: &[u8] = include_bytes!(concat!(env!("USER_PROGRAMS"), "/shell"));

/// Temporary emergency stack used until our own page tables are live.
static mut EARLY_FAULT_STACK: [u8; 16384] = [0; 16384];

pub static KERNEL_SPACE: SpinLock<Option<AddressSpace>> = SpinLock::new(None);

/// Builds the kernel's page tables with strict permissions. Returns the
/// tables' root, the new kernel stack top and the double-fault stack top.
/// The caller switches to the tables and the stack together, because the
/// current stack is only reachable through the bootloader's direct map.
fn setup_memory() -> (u64, u64, u64) {
    let boot_map = HHDM
        .response()
        .expect("bootloader gave no direct map")
        .offset;
    memory::set_hhdm(boot_map);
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

    // 2. The direct map of physical memory, at a random address: never
    //    executable.
    let highest = memmap
        .entries()
        .iter()
        .map(|e| e.base + e.length)
        .max()
        .unwrap_or(0);
    let direct = random_direct_map_base(boot_map, highest);
    DIRECT_MAP.store(direct, Ordering::Relaxed);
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
        space.map_range(direct + base, base, stop - base, flags, huge);
    }

    // 3. Stacks with guard pages, in a region the direct map never reaches.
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

    let root = space.root();
    *KERNEL_SPACE.lock() = Some(space);
    (root, stack_top, fault_top)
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

    save_boot_facts();
    let (root, stack_top, fault_top) = setup_memory();
    gdt::set_double_fault_stack(fault_top);

    // SAFETY: switch to the kernel's own page tables and guarded stack in
    // one step and never come back. The new tables don't map the
    // bootloader's direct map, where the current stack lives, so nothing
    // may touch the stack in between.
    unsafe {
        core::arch::asm!(
            "mov cr3, {root}",
            "mov rsp, {stack}",
            "xor ebp, ebp",
            "call {next}",
            "ud2",
            root = in(reg) root,
            stack = in(reg) stack_top,
            next = sym kmain_on_kernel_stack,
            options(noreturn),
        );
    }
}

/// The rest of boot, running on the kernel's own page tables and guarded
/// stack. The bootloader's memory is no longer reachable from here.
extern "C" fn kmain_on_kernel_stack() -> ! {
    let boot_map = memory::hhdm();
    BOOT_MAP.store(boot_map, Ordering::Relaxed);
    let direct = DIRECT_MAP.load(Ordering::Relaxed);
    memory::set_hhdm(direct);
    cpu::flush_global_tlb();
    CONSOLE.lock().move_framebuffer(boot_map, direct);
    kprintln!(
        "Kernel loaded at {:#x}, memory map at {:#x}",
        // SAFETY: a linker symbol; we only take its address.
        unsafe { symbol(&__kernel_start) },
        direct
    );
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

    if boot_flag(FLAG_TEST_EXIT) {
        let space_guard = KERNEL_SPACE.lock();
        let space = space_guard.as_ref().unwrap();
        // SAFETY: linker symbols; we only take their addresses.
        let (text, rodata) = unsafe { (symbol(&__text_start), symbol(&__rodata_start)) };
        let layout = selftest::KernelLayout {
            text,
            rodata,
            text_phys: text.wrapping_sub(KERNEL_PHYS_OFFSET.load(Ordering::Relaxed)),
            stack_guard: KERNEL_STACK_GUARD,
            boot_map: BOOT_MAP.load(Ordering::Relaxed),
        };
        let passed = selftest::run(space, &layout);
        drop(space_guard);
        kprintln!();
        if !passed {
            selftest::finish(false);
        }
        if boot_flag(FLAG_TEST_STACK_OVERFLOW) {
            selftest::overflow_stack();
        }
    }

    TEST_MODE.store(boot_flag(FLAG_TEST_EXIT), Ordering::Relaxed);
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
/// The shell may read keys and write to the screen, ask the echo service
/// to shout, and list programs. Nothing else: not even the system log.
const SHELL_CAPS: [(usize, process::Capability); 3] = [
    (0, process::Capability::Console),
    (1, ECHO_TX),
    (2, process::Capability::SystemInfo),
];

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

    apic::init();
    if apic::COUNTS_PER_TICK.load(Ordering::Relaxed) != 0 {
        kprintln!("Timer: {} ticks a second", apic::TICKS_PER_SECOND);
    } else {
        kprintln!("Timer: could not be measured, using a rough guess");
    }
    kprintln!();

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
    process::start();
}

/// Called whenever no user program can run any more: first when the demo
/// programs are done (then the shell starts), and again when the shell
/// exits. Returns the next program to start, if any.
pub fn after_programs(outcomes: &[Option<process::Outcome>]) -> Option<process::Next> {
    use process::State;
    activate_kernel_space();
    kprintln!();
    let test = TEST_MODE.load(Ordering::Relaxed);
    let find = |name: &str| outcomes.iter().flatten().find(|o| o.name == name).copied();
    let state = |name: &str| find(name).map(|o| o.state);
    let ended = |name: &str| find(name).map_or(0, |o| o.ended);

    if SHELL_STARTED.load(Ordering::Relaxed) {
        if test {
            kprintln!("Shell tests:");
            let mut all = selftest::check(
                "Shell ran its commands and exited cleanly",
                state("shell") == Some(State::Exited(0)),
            );
            all &= selftest::check(
                "Shell was refused the system log it never had",
                process::DENIALS.load(Ordering::Relaxed) == 7,
            );
            kprintln!();
            selftest::finish(all);
        }
        return None;
    }

    if test {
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
            "Timer measured against the PC's clock chip",
            apic::COUNTS_PER_TICK.load(Ordering::Relaxed) != 0,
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
    if test && !boot_flag(FLAG_TEST_SHELL) {
        selftest::finish(true);
    }
    kprintln!();
    SHELL_STARTED.store(true, Ordering::Relaxed);
    Some(process::Next {
        name: "shell",
        image: SHELL,
        grants: &SHELL_CAPS,
    })
}

/// The shell has closed and nothing else will run.
pub fn halt_after_programs() -> ! {
    kprintln!("The shell has closed. It is safe to turn the computer off.");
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
