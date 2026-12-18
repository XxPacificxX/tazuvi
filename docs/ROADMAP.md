# Roadmap

Each step ends with something that boots and works.

## Step 1: Boot a tiny kernel ✅

- Rust kernel loaded by the Limine bootloader on x86_64, BIOS and UEFI
- Serial port log and on-screen text console
- CPU protections switched on at boot: NX, write protect, SMEP, SMAP, UMIP
- W^X kernel memory layout
- Automated boot test in QEMU, run by CI on every change

## Step 2: Build the secure core

- Interrupts and exceptions, so crashes are caught and reported
- Physical memory allocator and the kernel's own page tables
- Separate address spaces for processes, so programs can't read each other's memory
- Capability-based permissions: a program can only use what it was handed
- Message passing (IPC) between programs, the only way they can talk
- Kernel stack guard pages and address space layout randomization (KASLR)

## Step 3: Make it usable

- First user-space programs and a simple shell
- Drivers for keyboard, disk and network, each in its own sandbox
- Encrypted file system, with keys tied to the user's password
- Secure boot chain so the device refuses to run tampered code

## Step 4: Run on real devices

- A PC or laptop first
- Then a phone, on open hardware such as an ARM or RISC-V board
