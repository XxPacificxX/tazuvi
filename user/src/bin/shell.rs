//! The Tazuvi shell: type a command, see the result.
//!
//! Capabilities: slot 0 = Console (keys and screen), slot 1 = send to the
//! echo service, slot 2 = SystemInfo. It has no Log capability on purpose,
//! so `log` shows the kernel refusing a request.

#![no_std]
#![no_main]

use tazuvi::{Held, NO_CAPABILITY, call, exit, inspect, log, processes, read, uptime_ms, write};

const CONSOLE: u64 = 0;
const ECHO: u64 = 1;
const INFO: u64 = 2;

const PROMPT: &str = "tazuvi> ";
const MAX_LINE: usize = 120;

const HELP: &str = "Commands:
  help          show this list
  caps          show the permissions this shell holds
  ps            list programs and what they are doing
  echo <text>   ask the echo service to shout your text back
  uptime        time since the system started
  log <text>    try to write to the system log (not allowed)
  clear         clear the screen
  exit          close the shell
";

fn print(text: &str) {
    write(CONSOLE, text.as_bytes());
}

fn print_bytes(bytes: &[u8]) {
    write(CONSOLE, bytes);
}

fn print_number(mut n: u64) {
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    print_bytes(&digits[i..]);
}

fn trim(mut text: &[u8]) -> &[u8] {
    while let [b' ', rest @ ..] = text {
        text = rest;
    }
    while let [rest @ .., b' '] = text {
        text = rest;
    }
    text
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    print("Tazuvi shell. Type help to see what it can do.\n");
    print(PROMPT);
    let mut line = [0u8; MAX_LINE];
    let mut len = 0;
    let mut last_was_cr = false;
    let mut keys = [0u8; 64];
    loop {
        let n = read(CONSOLE, &mut keys);
        if n < 0 {
            exit(1);
        }
        for &key in &keys[..n as usize] {
            let after_cr = core::mem::replace(&mut last_was_cr, key == b'\r');
            match key {
                // A terminal may send Enter as "\r\n": count it once.
                b'\n' if after_cr => {}
                b'\r' | b'\n' => {
                    print("\n");
                    run(&line[..len]);
                    len = 0;
                    print(PROMPT);
                }
                0x08 | 0x7F => {
                    if len > 0 {
                        len -= 1;
                        print("\x08 \x08");
                    }
                }
                // Ctrl+C: drop the line.
                0x03 => {
                    print("^C\n");
                    len = 0;
                    print(PROMPT);
                }
                0x20..0x7F if len < MAX_LINE => {
                    line[len] = key;
                    len += 1;
                    print_bytes(&[key]);
                }
                _ => {}
            }
        }
    }
}

fn run(line: &[u8]) {
    let line = trim(line);
    let (command, rest) = match line.iter().position(|&b| b == b' ') {
        Some(i) => (&line[..i], trim(&line[i + 1..])),
        None => (line, &line[line.len()..]),
    };
    match command {
        b"" => {}
        b"help" => print(HELP),
        b"caps" => caps(),
        b"ps" => ps(),
        b"echo" => echo(rest),
        b"uptime" => uptime(),
        b"log" => try_log(rest),
        b"clear" => print("\x0c"),
        b"exit" => {
            print("Goodbye.\n");
            exit(0);
        }
        _ => {
            print("Unknown command: ");
            print_bytes(command);
            print(". Type help for the list.\n");
        }
    }
}

fn caps() {
    print("This shell holds:\n");
    for slot in 0.. {
        let Some((held, lent)) = inspect(slot) else {
            break;
        };
        let what = match held {
            Held::Empty => continue,
            Held::Log => "write to the system log",
            Held::Endpoint {
                id: 0, send: true, ..
            } => "send messages to the echo service",
            Held::Endpoint { send: true, .. } => "send messages to a service",
            Held::Endpoint { .. } => "receive messages for a service",
            Held::Console => "read keys and write to the screen",
            Held::SystemInfo => "see the list of programs",
            Held::Unknown => "a permission this shell doesn't know",
        };
        print("  slot ");
        print_number(slot);
        print(": ");
        print(what);
        print(if lent { " (lent)\n" } else { "\n" });
    }
    print("The kernel refuses everything else.\n");
}

fn ps() {
    let mut report = [0u8; 1024];
    let n = processes(INFO, &mut report);
    if n < 0 {
        print("The kernel refused to list programs.\n");
        return;
    }
    print("  id name       held    doing\n");
    print_bytes(&report[..n as usize]);
}

fn echo(text: &[u8]) {
    if text.is_empty() {
        print("Usage: echo <text>\n");
        return;
    }
    let mut reply = [0u8; 256];
    let n = call(ECHO, text, &mut reply);
    if n < 0 {
        print("The echo service did not answer.\n");
        return;
    }
    print_bytes(&reply[..n as usize]);
    print("\n");
}

fn uptime() {
    let ms = uptime_ms();
    print("Up ");
    print_number(ms / 1000);
    print(".");
    let hundredths = ms % 1000 / 10;
    if hundredths < 10 {
        print("0");
    }
    print_number(hundredths);
    print(" seconds\n");
}

fn try_log(text: &[u8]) {
    // Slot 0 holds the Console, not a Log capability, so this must fail.
    let text = core::str::from_utf8(text).unwrap_or("?");
    if log(CONSOLE, text) == NO_CAPABILITY {
        print("Refused: this shell was never given a Log capability.\n");
    } else {
        print("The log accepted it. That should not happen.\n");
    }
}
