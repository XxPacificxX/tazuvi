# Roadmap

Each step ends with something that boots and works.

## Step 1: Boot a tiny kernel ✅

- Rust kernel loaded by the Limine bootloader on x86_64, BIOS and UEFI
- Serial port log and on-screen text console
- CPU protections switched on at boot: NX, write protect, SMEP, SMAP, UMIP
- W^X kernel memory layout
- Automated boot test in QEMU, run by CI on every change

## Step 2: Build the secure core (in progress)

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
- [ ] Timer interrupts and preemptive scheduling, so one program can't hog the CPU
- [ ] Address space layout randomization (KASLR)
- [ ] Programs can be granted, passed and revoked capabilities at run time

## Step 3: Make it usable

- First user-space programs and a simple shell
- Drivers for keyboard, disk and network, each in its own sandbox
- Encrypted file system, with keys tied to the user's password
- Secure boot chain so the device refuses to run tampered code

## Step 4: Run on real devices

- A PC or laptop first
- Then a phone, on open hardware such as an ARM or RISC-V board
