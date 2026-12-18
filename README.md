# Tazuvi

Tazuvi is an open source, security-first operating system for computers and,
later, phones. It is written from scratch in Rust, for people and businesses
who want devices they can trust.

**Our promise:** all the code is public, nothing is collected about you by
default, and your data is never sold.

## Status

Steps 1 and 2 of the [roadmap](docs/ROADMAP.md) are done: the secure core
works. The kernel boots on x86_64 PCs (legacy BIOS and UEFI) at a random
address, switches on the CPU's hardware protections, and runs on its own
strict page tables. It starts user programs in isolated memory, shares the
CPU between them with a timer, lets them act only through capabilities that
can be lent and taken back, and lets them talk only through kernel-checked
messages. Self-tests prove each of these protections on every test boot.

![Tazuvi running three programs, one of them hostile](docs/secure-core.png)

## How programs work

Every program runs in its own address space and starts with a fixed set of
**capabilities** in numbered slots: for example "may write to the log" in slot
0 and "may send to the echo service" in slot 1. A program names a slot when it
asks the kernel for something. An empty slot, or a capability without the
needed right, is refused and written to the audit log.

A service can also **lend** a client a copy of one of its capabilities with
a reply, and **revoke** it later. Lent copies also stop working when the
program that lent them ends.

The demo at boot runs six programs:

| Program | Capabilities | What happens |
| --- | --- | --- |
| `spinner` | Log, CPU time limit | Never gives up the CPU; the timer shares the CPU anyway, then stops it at its limit |
| `echo` | Log, receive on the echo endpoint | Answers every message in capitals |
| `pinger` | Log, send to the echo endpoint | Gets its reply, then is refused when it tries things it wasn't given |
| `intruder` | none | Every request is refused; reading kernel memory crashes only itself |
| `keeper` | Log, receive on the keeper endpoint, a Log capability to lend | Lends a Log capability on request and takes it back when told |
| `guest` | send to the keeper endpoint | Refused, borrows Log, writes, is refused again after the keeper revokes it |

System calls (`syscall` instruction, number in `rax`, arguments in `rdi`,
`rsi`, `rdx`, `r10`, `r8`, `r9`, result in `rax`, negative on error):

| Number | Call | Needs |
| --- | --- | --- |
| 0 | `exit(code)` | nothing |
| 1 | `log(slot, text, len)` | Log capability |
| 2 | `call(slot, message, len, reply, reply_len, receive_slot)` | Endpoint with send right; `receive_slot` is an empty slot for a lent capability, or `-1` |
| 3 | `recv(slot, buffer, len)` | Endpoint with receive right |
| 4 | `reply(message, len, lend_slot)` | a message received with `recv`; `lend_slot` is a capability to lend, or `-1` |
| 5 | `yield()` | nothing |
| 6 | `revoke(slot)` | a capability in `slot`; takes back every copy lent from it |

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

## Build and run

You need Linux (or WSL on Windows) with:

- [rustup](https://rustup.rs) (the right Rust version installs itself from
  `rust-toolchain.toml`; the kernel build also builds the user programs)
- `qemu-system-x86_64`, `xorriso`, `make`, `git` and a C compiler
- optional: `ovmf` to test UEFI boot

On Ubuntu or Debian:

```sh
sudo apt install qemu-system-x86 xorriso ovmf build-essential git
```

Then:

```sh
make run    # build a bootable ISO and start it in QEMU
make test   # boot without a screen and run the kernel self-tests (BIOS and UEFI)
```

The bootable image is written to `build/os.iso`. You can also write it to a USB
stick and boot a real PC from it.

## Layout

| Path | What it is |
| --- | --- |
| `kernel/` | The kernel, in Rust |
| `user/` | User programs and the small runtime they share |
| `kernel/linker.ld` | Memory layout of the kernel, with W^X segments |
| `boot/` | Boot menu configuration for the Limine bootloader |
| `scripts/boot-test.sh` | Automated boot test used by `make test` and CI |
| `docs/ROADMAP.md` | The plan, step by step |

## License

Dual licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at
your option.
