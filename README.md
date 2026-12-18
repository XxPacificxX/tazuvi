# Tazuvi

Tazuvi is an open source, security-first operating system for computers and,
later, phones. It is written from scratch in Rust, for people and businesses
who want devices they can trust.

**Our promise:** all the code is public, nothing is collected about you by
default, and your data is never sold.

![Tazuvi booting in QEMU](docs/first-boot.png)

## Status

Step 1 of the [roadmap](docs/ROADMAP.md) is done and step 2 is under way.
The kernel boots on x86_64 PCs (legacy BIOS and UEFI), switches on the CPU's
hardware protections, catches crashes, runs on its own strict page tables
with a guarded stack, and proves those protections with self-tests on every
test boot.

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
  `rust-toolchain.toml`)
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
| `kernel/linker.ld` | Memory layout of the kernel, with W^X segments |
| `boot/` | Boot menu configuration for the Limine bootloader |
| `scripts/boot-test.sh` | Automated boot test used by `make test` and CI |
| `docs/ROADMAP.md` | The plan, step by step |

## License

Dual licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at
your option.
