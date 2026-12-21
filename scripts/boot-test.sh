#!/usr/bin/env bash
# Boots the kernel in QEMU with no screen and checks the result.
#
# Each case boots with a kernel command line and passes when the kernel
# exits QEMU with status 33 (self-tests passed) and the serial log contains
# the expected line. A case can also type a file into the serial port, as
# if someone were at the keyboard. Cases run with legacy BIOS, and again with UEFI when
# OVMF is installed (set OVMF=/path/to/OVMF.fd to use another file).
set -u
OVMF="${OVMF:-/usr/share/ovmf/OVMF.fd}"
failed=0

# name | kernel command line | line the serial log must contain | typed input
CASES=(
    "selftest|test-exit|self-tests passed|"
    "stack-guard|test-exit test-stack-overflow|Stack guard page caught a kernel stack overflow|"
    "shell|test-exit test-shell|HELLO FROM THE SHELL|scripts/shell-test.txt"
)

type_when_ready() {
    local log="$1" input="$2"
    for _ in $(seq 600); do
        grep -q "Tazuvi shell" "$log" 2>/dev/null && break
        sleep 0.1
    done
    cat "$input"
}

run_case() {
    local name="$1" iso="$2" expect="$3" input="$4" firmware="$5"; shift 5
    local log="build/serial-$name-$firmware.log"
    rm -f "$log"
    local qemu=(timeout 60 qemu-system-x86_64 -M q35 -cpu max -m 256M -no-reboot
        -cdrom "$iso" -display none -monitor none
        -device isa-debug-exit,iobase=0xf4,iosize=0x04 "$@")
    if [ -n "$input" ]; then
        # Type only once the shell is up: firmware may read the serial port
        # as a console during boot and swallow anything sent earlier.
        type_when_ready "$log" "$input" | "${qemu[@]}" -serial stdio > "$log"
    else
        "${qemu[@]}" -serial "file:$log"
    fi
    local status=$?
    echo "---- $name ($firmware) ----"
    sed 's/\x1b\[[0-9;]*[A-Za-z]//g' "$log" 2>/dev/null
    if [ "$status" -eq 33 ] && grep -q "$expect" "$log"; then
        echo "PASS: $name ($firmware)"
    else
        echo "FAIL: $name ($firmware): QEMU exit status $status, expected 33"
        failed=1
    fi
}

rm -f build/serial-*-*.log
for case in "${CASES[@]}"; do
    IFS='|' read -r name cmdline expect input <<< "$case"
    iso="build/tazuvi-test-$name.iso"
    ./scripts/make-iso.sh "$iso" "$cmdline"
    run_case "$name" "$iso" "$expect" "$input" bios
    if [ -f "$OVMF" ]; then
        run_case "$name" "$iso" "$expect" "$input" uefi -bios "$OVMF"
    else
        echo "SKIP: $name (uefi): no OVMF firmware at $OVMF"
    fi
done
# Address randomization: every boot should put the kernel and its memory
# map somewhere else.
runs=$(ls build/serial-*-*.log | wc -l)
check_random() {
    local what="$1" pattern="$2" distinct
    distinct=$(grep -ho "$pattern 0x[0-9a-f]*" build/serial-*-*.log | sort -u | wc -l)
    if [ "$runs" -gt 1 ] && [ "$distinct" -lt 2 ]; then
        echo "FAIL: random $what: the same address in all $runs boots"
        failed=1
    else
        echo "PASS: random $what: $distinct different addresses in $runs boots"
    fi
}
check_random "kernel address" "Kernel loaded at"
check_random "memory map address" "memory map at"
exit $failed
