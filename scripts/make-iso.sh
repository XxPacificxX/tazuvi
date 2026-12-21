#!/usr/bin/env bash
# Builds a bootable ISO (BIOS + UEFI) from the kernel.
# Usage: make-iso.sh <output.iso> [kernel command line]
set -euo pipefail
OUT="$1"
CMDLINE="${2:-}"
KERNEL="kernel/target/x86_64-unknown-none/release/tazuvi-kernel"
LIMINE="build/limine"
ROOT="build/iso_root-$(basename "$OUT" .iso)"

rm -rf "$ROOT"
mkdir -p "$ROOT/boot/limine" "$ROOT/EFI/BOOT"
cp "$KERNEL" "$ROOT/boot/tazuvi-kernel"
if [ -n "$CMDLINE" ]; then
    sed "s|^\( *\)path: boot():/boot/tazuvi-kernel|&\n\1cmdline: $CMDLINE|; s|^timeout: .*|timeout: 0|" \
        boot/limine.conf > "$ROOT/boot/limine/limine.conf"
else
    cp boot/limine.conf "$ROOT/boot/limine/limine.conf"
fi
cp "$LIMINE/limine-bios.sys" "$LIMINE/limine-bios-cd.bin" "$LIMINE/limine-uefi-cd.bin" "$ROOT/boot/limine/"
cp "$LIMINE/BOOTX64.EFI" "$LIMINE/BOOTIA32.EFI" "$ROOT/EFI/BOOT/"
xorriso -as mkisofs -V TAZUVI -R -r -J -b boot/limine/limine-bios-cd.bin \
    -no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
    -apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin \
    -efi-boot-part --efi-boot-image --protective-msdos-label \
    "$ROOT" -o "$OUT" 2>/dev/null
"$LIMINE/limine" bios-install "$OUT" 2>/dev/null
