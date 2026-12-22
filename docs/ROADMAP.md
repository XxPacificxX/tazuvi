# Roadmap

Tazuvi is built on two tracks at once:

- **Linux products, now.** Tazuvi Desktop and Tazuvi Phone run on hardened
  Linux, so they work on real laptops and Linux phones today. Their own code
  is in Swift (phone), C++ (services), C# (business console), Python (tools)
  and HTML and CSS (website and dashboards).
- **The Rust secure core, long term.** Our own memory-safe microkernel
  (steps 1 to 4 below), which can replace the Linux kernel once it is ready.

## Linux products

- [x] Tazuvi Desktop hardening for Ubuntu 24.04: firewall, kernel settings,
      no crash or usage reporting, network privacy, automatic updates, and
      a checker that reports each protection (`desktop/`)
- [x] Privacy ledger service in C++ that records which app connects where,
      sandboxed by systemd (`services/ledger/`)
- [x] Tazuvi Phone privacy core in Swift: kill switch status, app permission
      grants, ledger summary (`phone/`)
- [x] Tazuvi Console in C#: enroll and lock devices, one policy for all,
      audit log, HTML and CSS dashboard (`console/`)
- [x] One command to build and test every part, run by CI
- [x] Install packages (.deb) for every part; Tazuvi Console runs as a
      locked-down system service
- [x] Tazuvi Desktop installer built from Ubuntu's signed installer, tested
      on every change by a full install on a virtual computer with Secure Boot
- [x] Release workflow: tagged releases with checksums and signed build records
- [ ] Try the installer on real laptops; first-start setup so a buyer picks
      their own account and disk passphrase on a preinstalled computer
- [ ] A signed apt repository so updates to Tazuvi arrive with Ubuntu's
- [ ] Phone settings app on GTK 4 and libadwaita, tested on a PinePhone or
      Librem 5 running postmarketOS
- [ ] Enforce phone permission grants with the system sandbox
- [ ] A device agent that checks in with Tazuvi Console and applies its
      policy; HTTPS and several administrators for the console

## Rust secure core

Each step ends with something that boots and works.

### Step 1: Boot a tiny kernel ✅

- Rust kernel loaded by the Limine bootloader on x86_64, BIOS and UEFI
- Serial port log and on-screen text console
- CPU protections switched on at boot: NX, write protect, SMEP, SMAP, UMIP
- W^X kernel memory layout
- Automated boot test in QEMU, run by CI on every change

### Step 2: Build the secure core ✅

- [x] Exceptions are caught and reported clearly, with a separate emergency
      stack for double faults
- [x] Physical frame allocator that zeroes every frame before handing it out
- [x] The kernel's own page tables: code read-only, data never executable,
      and the direct map of RAM never executable and read-only over the
      kernel image
- [x] Kernel stack with an unmapped guard page, tested by overflowing it
- [x] Boot-time self-tests that try to break these rules on the real CPU
- [x] User programs in separate address spaces, loaded by a strict ELF loader
      that refuses writable-and-executable memory
- [x] Capability-based permissions: a program can only use what it was handed,
      and every refusal is written to an audit log
- [x] Synchronous message passing (call, receive, reply) between programs,
      copied by the kernel so no program sees another's memory
- [x] A crashing or hostile program is stopped without affecting the rest
- [x] Timer interrupts and preemptive scheduling, so one program can't hog
      the CPU, plus optional CPU time limits per program
- [x] Kernel address space layout randomization (KASLR): the kernel loads at
      a new random address on every boot
- [x] Services can lend capabilities to clients at run time and take them
      back; lent copies also die with the program that lent them

Follow-ups found along the way:

- [x] Randomize the base of the direct map of physical memory too: the
      kernel builds its own direct map at a random 1 GiB aligned address
      and never maps the bootloader's one
- [x] Calibrate the timer against a known clock: the APIC timer is measured
      against the PIT at boot and ticks 100 times a second

### Step 3: Make it usable (in progress)

- [x] Keyboard and serial input, queued for programs that hold a Console
      capability (polled on each timer tick for now)
- [x] A shell, `shell`, started once the demo programs finish. It holds only
      Console, send-to-echo and SystemInfo capabilities, and its `log`
      command shows the kernel refusing a permission it was never given
- [x] Boot test that types commands into the shell and checks the answers
- [ ] Interrupt routing (I/O APIC) so drivers get interrupts instead of
      the kernel polling
- [ ] Drivers for keyboard, disk and network, each in its own sandbox, with
      capabilities for exactly the I/O ports, memory and interrupts they need
- [ ] Encrypted file system, with keys tied to the user's password
- [ ] Secure boot chain so the device refuses to run tampered code

### Step 4: Run on real devices

- A PC or laptop first
- Then a phone, on open hardware such as an ARM or RISC-V board
