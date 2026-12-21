# Build, run and test the OS.
#
#   make run     build a bootable ISO and start it in QEMU
#   make test    boot headless, run the kernel self-tests (BIOS and UEFI)
#   make iso     only build the ISO (build/tazuvi.iso)

LIMINE_TAG := v11.4.1-binary
LIMINE_URL := https://github.com/limine-bootloader/limine.git

KERNEL  := kernel/target/x86_64-unknown-none/release/tazuvi-kernel
LIMINE  := build/limine
QEMU    := qemu-system-x86_64
QEMU_FLAGS := -M q35 -cpu max -m 256M -no-reboot

.PHONY: all kernel iso run test clean

all: iso

kernel:
	cd kernel && cargo build --release

$(LIMINE)/limine:
	rm -rf $(LIMINE)
	git clone --depth 1 --branch $(LIMINE_TAG) $(LIMINE_URL) $(LIMINE)
	$(MAKE) -C $(LIMINE)

iso: kernel $(LIMINE)/limine
	./scripts/make-iso.sh build/tazuvi.iso
	@echo "Built build/tazuvi.iso"

run: iso
	$(QEMU) $(QEMU_FLAGS) -cdrom build/tazuvi.iso -serial stdio

test: kernel $(LIMINE)/limine
	./scripts/boot-test.sh

clean:
	rm -rf build
	cd kernel && cargo clean
