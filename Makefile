# Build, run and test the OS.
#
#   make run     build a bootable ISO and start it in QEMU
#   make test    boot it headless and check that it reaches "boot ok"
#   make iso     only build the ISO (build/os.iso)

LIMINE_TAG := v11.4.1-binary
LIMINE_URL := https://github.com/limine-bootloader/limine.git

KERNEL  := kernel/target/x86_64-unknown-none/release/kernel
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

# $(1) = output ISO, $(2) = boot menu config
define make_iso
	rm -rf build/iso_root-$(notdir $(1))
	mkdir -p build/iso_root-$(notdir $(1))/boot/limine build/iso_root-$(notdir $(1))/EFI/BOOT
	cp $(KERNEL) build/iso_root-$(notdir $(1))/boot/kernel
	cp $(2) build/iso_root-$(notdir $(1))/boot/limine/limine.conf
	cp $(LIMINE)/limine-bios.sys $(LIMINE)/limine-bios-cd.bin $(LIMINE)/limine-uefi-cd.bin \
	   build/iso_root-$(notdir $(1))/boot/limine/
	cp $(LIMINE)/BOOTX64.EFI $(LIMINE)/BOOTIA32.EFI build/iso_root-$(notdir $(1))/EFI/BOOT/
	xorriso -as mkisofs -R -r -J -b boot/limine/limine-bios-cd.bin \
	   -no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
	   -apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin \
	   -efi-boot-part --efi-boot-image --protective-msdos-label \
	   build/iso_root-$(notdir $(1)) -o $(1) 2>/dev/null
	$(LIMINE)/limine bios-install $(1) 2>/dev/null
endef

iso: kernel $(LIMINE)/limine
	$(call make_iso,build/os.iso,boot/limine.conf)
	@echo "Built build/os.iso"

build/os-test.iso: kernel $(LIMINE)/limine
	$(call make_iso,build/os-test.iso,boot/limine-test.conf)

run: iso
	$(QEMU) $(QEMU_FLAGS) -cdrom build/os.iso -serial stdio

test: build/os-test.iso
	./scripts/boot-test.sh build/os-test.iso

clean:
	rm -rf build
	cd kernel && cargo clean
