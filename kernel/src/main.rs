//! The kernel entry point.
//!
//! Step 1 of the roadmap: boot on a real x86_64 machine (or QEMU) through the
//! Limine bootloader, switch on the CPU's security features, and report what
//! hardware we found on the screen and the serial port.

#![no_std]
#![no_main]
#![deny(unsafe_op_in_unsafe_fn)]

mod console;
mod cpu;
mod serial;
mod sync;

use core::fmt::Write;
use core::panic::PanicInfo;

use console::Console;
use limine::memmap::MEMMAP_USABLE;
use limine::request::{
    BootloaderInfoRequest, ExecutableCmdlineRequest, FramebufferRequest, MemmapRequest,
};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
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

fn set_color(color: u32) {
    CONSOLE.lock().set_color(color);
}

fn status(label: &str, on: bool) {
    kprint!("  {:<34}", label);
    set_color(if on { console::GOOD } else { console::WARN });
    kprintln!("{}", if on { "on" } else { "not supported" });
    set_color(console::TEXT);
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

    if let Some(info) = BOOTLOADER_INFO.response() {
        kprintln!("Booted by {} {}", info.name(), info.version());
    }

    if let Some(memmap) = MEMORY_MAP.response() {
        let usable: u64 = memmap
            .entries()
            .iter()
            .filter(|e| e.type_ == MEMMAP_USABLE)
            .map(|e| e.length)
            .sum();
        kprintln!(
            "Usable memory: {} MiB in {} regions",
            usable / (1024 * 1024),
            memmap.entries().len()
        );
    }
    kprintln!();

    kprintln!("Hardware protections:");
    let p = cpu::enable_protections();
    status("Never-execute data pages (NX)", p.nx);
    status("Read-only memory enforced (WP)", p.write_protect);
    status("Block kernel running user code", p.smep);
    status("Block kernel reading user data", p.smap);
    status("Hide CPU tables from apps (UMIP)", p.umip);
    kprintln!();

    // Automated tests look for this exact line on the serial port.
    kprintln!("boot ok");

    let cmdline = CMDLINE.response().map(|r| r.cmdline()).unwrap_or("");
    if cmdline.split_whitespace().any(|arg| arg == "test-exit") {
        exit_qemu(0x10);
    }

    cpu::halt_forever();
}

/// Ends a QEMU test run through the `isa-debug-exit` device.
/// QEMU exits with status `(code << 1) | 1`, so 0x10 becomes 33.
fn exit_qemu(code: u8) {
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
