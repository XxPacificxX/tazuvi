#!/usr/bin/env bash
# Boots the test ISO in QEMU with no screen and checks the serial log.
# A run passes when the kernel prints "boot ok" and exits QEMU with status 33.
# It always tests legacy BIOS boot, and also UEFI boot when OVMF is installed
# (set OVMF=/path/to/OVMF.fd to point at a different firmware file).
set -u
ISO="$1"
OVMF="${OVMF:-/usr/share/ovmf/OVMF.fd}"
failed=0

boot() {
    local name="$1"; shift
    local log="build/serial-$name.log"
    rm -f "$log"
    timeout 60 qemu-system-x86_64 -M q35 -cpu max -m 256M -no-reboot \
        -cdrom "$ISO" -display none -serial "file:$log" \
        -device isa-debug-exit,iobase=0xf4,iosize=0x04 "$@"
    local status=$?
    echo "---- $name serial output ----"
    cat "$log" 2>/dev/null
    if [ "$status" -eq 33 ] && grep -q "boot ok" "$log"; then
        echo "PASS ($name)"
    else
        echo "FAIL ($name): QEMU exit status $status, expected 33"
        failed=1
    fi
}

boot bios
if [ -f "$OVMF" ]; then
    boot uefi -bios "$OVMF"
else
    echo "SKIP (uefi): no OVMF firmware at $OVMF"
fi
exit $failed
