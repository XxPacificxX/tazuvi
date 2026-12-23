<a href="https://xxpacificxx.github.io/tazuvi/"><img src="docs/readme/hero.jpg" width="100%" alt="Tazuvi. Open source, privacy first. Your devices should answer to you."></a>

<p align="center">
  <a href="https://xxpacificxx.github.io/tazuvi/"><b>Website</b></a> &nbsp;·&nbsp;
  <a href="https://github.com/XxPacificxX/tazuvi/releases/latest"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="docs/ROADMAP.md"><b>Roadmap</b></a> &nbsp;·&nbsp;
  <a href="#build-it-yourself"><b>Build it yourself</b></a> &nbsp;·&nbsp;
  <a href="https://xxpacificxx.github.io/tazuvi/security.html#report"><b>Report a security issue</b></a>
</p>

<p align="center">
  <a href="https://github.com/XxPacificxX/tazuvi/releases"><img src="https://img.shields.io/github/v/release/XxPacificxX/tazuvi?include_prereleases&label=release" alt="Latest release"></a>
  <a href="https://github.com/XxPacificxX/tazuvi/actions/workflows/ci.yml"><img src="https://github.com/XxPacificxX/tazuvi/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="https://github.com/XxPacificxX/tazuvi/actions/workflows/installer.yml"><img src="https://github.com/XxPacificxX/tazuvi/actions/workflows/installer.yml/badge.svg" alt="Desktop installer test status"></a>
</p>

Tazuvi is an operating system, phone and computer for people and businesses
who want privacy they can check. Every line of code is public. Your data is
never sold.

Tazuvi Phone and Tazuvi Desktop are built on hardened Linux, so they can run
on real hardware now. Our own memory-safe Rust microkernel boots today and is
the long-term secure core. The phone and computer hardware are concepts in
development.

<br>

<img src="docs/readme/os.jpg" width="100%" alt="Tazuvi OS, in development. The operating system that asks first.">

A tiny, memory-safe Rust kernel with every driver and app in its own sandbox.
Apps reach only what you hand them.
**[Explore Tazuvi OS](https://xxpacificxx.github.io/tazuvi/os.html)**

<br>

<img src="docs/readme/phone.jpg" width="100%" alt="Tazuvi Phone, concept. An off switch that means off.">

Three switches on the side physically cut the camera, the microphone and every
radio. No software can turn them back on.
**[See the phone](https://xxpacificxx.github.io/tazuvi/devices.html#phone)**

<br>

<img src="docs/readme/computers.jpg" width="100%" alt="Tazuvi Book and Station, concept. Computers that refuse tampered code.">

A laptop and a desk computer with open firmware, a webcam shutter, a mic
switch and a boot chain that checks itself.
**[See the computers](https://xxpacificxx.github.io/tazuvi/devices.html#book)**

<br>

<img src="docs/readme/business.jpg" width="100%" alt="Tazuvi for business. One console. Every device. Nothing sent to us.">

Clinics, law offices and shops run their whole fleet from a console they host
themselves. The software is free. Support and hardware are what we sell.
**[For business](https://xxpacificxx.github.io/tazuvi/business.html)**

<br>

<img src="docs/readme/boot.jpg" width="100%" alt="Live today. It already boots. The Tazuvi shell listing its three permissions, the running programs, and the kernel refusing it the system log.">

Steps one and two of the [roadmap](docs/ROADMAP.md) are done and step three
has begun. The real Tazuvi kernel boots on x86 PCs (legacy BIOS and UEFI),
places itself and its map of memory at random addresses, turns on the
processor's defences and runs on its own strict page tables. Programs live in
isolated memory, share the CPU through a timer, and act only through
permissions that can be lent and taken back. Then a shell starts and you can
type commands. Every change is booted automatically and must pass its
self-tests before it is accepted.
**[See the full boot screen](docs/secure-core.png)**

<br>

<img src="docs/readme/promise.jpg" width="100%" alt="Our promise. Zero bytes of your data sold. Ever.">

Nothing is collected by default, every line of code is public, and we earn our
living from service, never from you.
**[Read the promise](https://xxpacificxx.github.io/tazuvi/security.html)**

<br>

## What's being built

| Part | Language | What it does | Folder |
| --- | --- | --- | --- |
| Tazuvi Desktop | Linux, Python | Hardens Ubuntu 24.04: firewall, 28 kernel settings, no crash or usage reporting, Wi-Fi privacy, automatic security updates. Checks disk encryption and Secure Boot | [`desktop/`](desktop) |
| Tazuvi Phone core | Swift on Linux | Reads the phone's kill switches, keeps what each app may use, shows the privacy ledger | [`phone/`](phone) |
| Privacy ledger | C++ | Records which app connected to which address, kept on the device | [`services/ledger/`](services/ledger) |
| Tazuvi Console | C#, HTML, CSS | Dashboard a business hosts itself to enroll, lock and set policy for its devices | [`console/`](console) |
| Website | HTML, CSS | [xxpacificxx.github.io/tazuvi](https://xxpacificxx.github.io/tazuvi/) | [`website/`](website) |
| Secure core | Rust | Microkernel with capabilities, isolated programs and a shell | [`kernel/`](kernel), [`user/`](user) |

<img src="docs/console.png" width="100%" alt="Tazuvi Console: five devices, three protected, one locked, one needing an update, and 0 bytes sent to Tazuvi.">

## Install it

The latest release is [Tazuvi 0.1.0](https://github.com/XxPacificxX/tazuvi/releases/tag/v0.1.0),
an early preview for testing. Every file comes with a checksum and a signed
record of how GitHub built it.

| To get | Do this |
| --- | --- |
| Tazuvi Desktop on a new computer | Write the Tazuvi Desktop installer to a USB stick and start the computer from it ([how](desktop#the-installer)) |
| Tazuvi Desktop on Ubuntu 24.04 you already have | `sudo apt install ./tazuvi-ledger_*.deb ./tazuvi-desktop_*.deb`, then `sudo tazuvi-desktop apply` |
| Tazuvi Console for a business | `sudo apt install ./tazuvi-console_*.deb` on an Ubuntu 24.04 server, then `sudo tazuvi-console-token` ([more](console#install-on-a-server)) |
| The phone tool | `sudo apt install ./tazuvi-phone_*_arm64.deb` on Mobian or another Debian-based phone system |

Every change to the installer is tested on GitHub by installing it on a fresh
virtual computer with Secure Boot on and the disk encrypted, unlocking it,
and checking each protection.

## Build it yourself

Every part builds and tests with one command, and parts whose tools aren't
installed are skipped:

```sh
python3 tools/tazuvi.py list    # the parts and the tools each needs
python3 tools/tazuvi.py test    # build and test everything
python3 tools/tazuvi.py test ledger console
python3 tools/package.py        # build the install packages into dist/
```

| Part | Needs |
| --- | --- |
| desktop, website | Python 3.10 or newer |
| ledger | CMake and a C++17 compiler |
| console | .NET 8 SDK (`sudo apt install dotnet-sdk-8.0`) |
| phone | Swift 6 for Linux, from [swift.org](https://www.swift.org/install/linux/) |
| kernel | the tools below |

### The Rust kernel

You need Linux (or WSL on Windows) with:

- [rustup](https://rustup.rs) (the right Rust version installs itself from
  `rust-toolchain.toml`; the kernel build also builds the user programs)
- `qemu-system-x86_64`, `xorriso`, `make`, `git` and a C compiler
- optional: `ovmf` to test UEFI boot

On Ubuntu or Debian:

```sh
sudo apt install qemu-system-x86 xorriso ovmf build-essential git
git clone https://github.com/XxPacificxX/tazuvi
cd tazuvi
make run    # build a bootable ISO and start it in QEMU
make test   # boot without a screen and run the self-tests (BIOS and UEFI)
```

The bootable image is written to `build/tazuvi.iso`. You can also write it to a USB
stick and boot a real PC from it.

### Try the shell

Once the demo programs finish, the shell starts. Type in the QEMU window or
in the terminal you ran `make run` from:

| Command | What it does |
| --- | --- |
| `help` | Lists the commands |
| `caps` | Shows the three permissions the shell holds |
| `ps` | Lists every program and what it is doing |
| `echo <text>` | Sends your text to the echo service, which shouts it back |
| `uptime` | Time since the system started |
| `log <text>` | Tries to write to the system log, which the shell was never allowed to do |
| `clear` | Clears the screen |
| `exit` | Closes the shell |

## Design principles

- **Memory-safe language.** Rust rules out the memory bugs behind most
  security holes in operating systems written in C.
- **Microkernel.** The kernel stays tiny. Drivers, file systems and apps run as
  separate, isolated programs, so one bug can't take over the whole machine.
- **Least privilege.** A program gets only the access it is explicitly given
  (capabilities), never broad permissions by default.
- **W^X everywhere.** Memory is either writable or executable, never both.
- **Few dependencies.** Every outside library is code we have to trust, so we
  keep the list short and pin exact versions.

## How programs work

Every program runs in its own address space and starts with a fixed set of
**capabilities** in numbered slots: for example "may write to the log" in slot
0 and "may send to the echo service" in slot 1. A program names a slot when it
asks the kernel for something. An empty slot, or a capability without the
needed right, is refused and written to the audit log.

A service can also **lend** a client a copy of one of its capabilities with
a reply, and **revoke** it later. Lent copies also stop working when the
program that lent them ends.

<details>
<summary><b>The programs that run at boot</b></summary>

| Program | Capabilities | What happens |
| --- | --- | --- |
| `spinner` | Log, CPU time limit | Never gives up the CPU; the timer shares the CPU anyway, then stops it at its limit |
| `echo` | Log, receive on the echo endpoint | Answers every message in capitals |
| `pinger` | Log, send to the echo endpoint | Gets its reply, then is refused when it tries things it wasn't given |
| `intruder` | none | Every request is refused; reading kernel memory crashes only itself |
| `keeper` | Log, receive on the keeper endpoint, a Log capability to lend | Lends a Log capability on request and takes it back when told |
| `guest` | send to the keeper endpoint | Refused, borrows Log, writes, is refused again after the keeper revokes it |
| `shell` | Console, send to the echo endpoint, SystemInfo | Starts after the others finish and runs your commands |

</details>

<details>
<summary><b>System calls</b></summary>

`syscall` instruction, number in `rax`, arguments in `rdi`, `rsi`, `rdx`,
`r10`, `r8`, `r9`, result in `rax`, negative on error.

| Number | Call | Needs |
| --- | --- | --- |
| 0 | `exit(code)` | nothing |
| 1 | `log(slot, text, len)` | Log capability |
| 2 | `call(slot, message, len, reply, reply_len, receive_slot)` | Endpoint with send right; `receive_slot` is an empty slot for a lent capability, or `-1` |
| 3 | `recv(slot, buffer, len)` | Endpoint with receive right |
| 4 | `reply(message, len, lend_slot)` | a message received with `recv`; `lend_slot` is a capability to lend, or `-1` |
| 5 | `yield()` | nothing |
| 6 | `revoke(slot)` | a capability in `slot`; takes back every copy lent from it |
| 7 | `read(slot, buffer, len)` | Console capability; waits for keys |
| 8 | `write(slot, text, len)` | Console capability; plain text only, no escape codes |
| 9 | `processes(slot, buffer, len)` | SystemInfo capability; a text table of programs |
| 10 | `uptime()` | nothing; milliseconds since boot |
| 11 | `inspect(slot)` | nothing; what one of the caller's own slots holds |

</details>

## What's in this repository

| Path | What it is |
| --- | --- |
| `desktop/` | Tazuvi Desktop: hardening settings and the Python tool that applies and checks them |
| `phone/` | Tazuvi Phone's privacy core, in Swift |
| `services/ledger/` | The privacy ledger service, in C++ |
| `console/` | Tazuvi Console, in C# with an HTML and CSS dashboard |
| `tools/tazuvi.py` | One command to build and test every part |
| `tools/package.py`, `packaging/` | Builds the install packages (.deb) and their service files |
| `desktop/installer/` | Builds and tests the Tazuvi Desktop installer |
| `kernel/` | The kernel, in Rust (`kernel/linker.ld` lays out its W^X memory) |
| `user/` | User programs and the small runtime they share |
| `boot/` | Boot menu configuration for the Limine bootloader |
| `scripts/` | ISO builder, the automated boot test used by `make test` and CI, and the renderer for the README images |
| `website/` | The public website, published to GitHub Pages |
| `docs/ROADMAP.md` | The engineering plan, step by step |

## License

Tazuvi is free software, dual licensed under [MIT](LICENSE-MIT) or
[Apache 2.0](LICENSE-APACHE), at your option.
