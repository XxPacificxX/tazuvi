#!/usr/bin/env python3
"""Installs Tazuvi Desktop on a fresh virtual computer and checks the result.

    python3 desktop/installer/test/install_test.py build/tazuvi-desktop-test-amd64.iso

The virtual computer starts with UEFI firmware and Secure Boot on, like a
new laptop. The test installer erases its empty disk, installs Ubuntu's
desktop and the Tazuvi packages, and powers off. The computer then starts
from its disk, and a one-time service reports `tazuvi-desktop check` on the
serial port. Every protection must pass, except disk encryption, which the
automatic test install leaves off because no one is there to type a
passphrase at start-up.

Needs qemu-system-x86_64 and the ovmf firmware. It uses KVM when it can;
without it the install takes hours instead of minutes.
"""

import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

FIRMWARE = Path("/usr/share/OVMF/OVMF_CODE_4M.secboot.fd")
# Firmware settings with Microsoft's keys enrolled, as on retail laptops.
FIRMWARE_VARS = Path("/usr/share/OVMF/OVMF_VARS_4M.ms.fd")
EXPECTED_FAIL = {"Disk is encrypted"}
EXPECTED_SERVICES = ["tazuvi-ledger", "nftables", "gdm"]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    iso = Path(sys.argv[1]).resolve()
    work = Path(os.environ.get("TAZUVI_TEST_DIR", "build/install-test")).resolve()
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    for need in [FIRMWARE, FIRMWARE_VARS]:
        if not need.exists():
            sys.exit(f"missing {need}: sudo apt install ovmf")
    kvm = os.access("/dev/kvm", os.R_OK | os.W_OK)
    if not kvm:
        print("No KVM here: this will be very slow.", flush=True)

    disk = work / "disk.qcow2"
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", str(disk), "40G"], check=True)
    firmware_vars = work / "vars.fd"
    shutil.copyfile(FIRMWARE_VARS, firmware_vars)

    def machine(serial_log, extra):
        return ["qemu-system-x86_64",
                "-machine", f"q35,smm=on,accel={'kvm' if kvm else 'tcg'}",
                "-cpu", "host" if kvm else "max", "-m", "4096", "-smp", "2",
                "-global", "driver=cfi.pflash01,property=secure,value=on",
                "-drive", f"if=pflash,format=raw,unit=0,file={FIRMWARE},readonly=on",
                "-drive", f"if=pflash,format=raw,unit=1,file={firmware_vars}",
                "-drive", f"file={disk},if=virtio,format=qcow2",
                "-netdev", "user,id=net0", "-device", "virtio-net-pci,netdev=net0",
                "-display", "none", "-serial", f"file:{serial_log}", "-no-reboot", *extra]

    install_log = work / "install-serial.log"
    print("Installing from the test installer (powers off when done)...", flush=True)
    elapsed = run_until_off(machine(install_log, ["-cdrom", str(iso)]), 90 * 60, install_log)
    print(f"Install finished in {elapsed / 60:.0f} minutes.", flush=True)

    boot_log = work / "first-boot-serial.log"
    print("Starting the installed computer...", flush=True)
    run_until_off(machine(boot_log, []), 20 * 60, boot_log)
    return verify(boot_log.read_text(errors="replace"))


def run_until_off(command, timeout, log):
    start = time.monotonic()
    process = subprocess.Popen(command)
    try:
        process.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        process.kill()
        show_tail(log)
        sys.exit(f"the virtual computer was still running after {timeout // 60} minutes")
    if process.returncode != 0:
        show_tail(log)
        sys.exit(f"qemu exited with {process.returncode}")
    return time.monotonic() - start


def show_tail(log):
    if log.exists():
        lines = log.read_text(errors="replace").splitlines()
        print("\n".join(["--- last lines of " + log.name, *lines[-60:]]))


def verify(serial):
    if "TAZUVI-TEST-DONE" not in serial:
        print(serial[-4000:])
        sys.exit("the installed computer never reported its protections")
    report = serial.split("TAZUVI-CHECK-BEGIN", 1)[1].split("TAZUVI-CHECK-END", 1)[0]
    results = json.loads(report[report.index("["):report.rindex("]") + 1])
    problems = []
    print("\nProtections on the newly installed computer:")
    for r in results:
        print(f"  {r['state']:8} {r['name']:48} {r['detail']}")
        expected = "fail" if r["name"] in EXPECTED_FAIL else "pass"
        if r["state"] != expected:
            problems.append(f"{r['name']}: {r['state']}, expected {expected}")
    for service in EXPECTED_SERVICES:
        state = next((line.split()[2] for line in serial.splitlines()
                      if line.startswith(f"TAZUVI-SERVICE {service} ")), "missing")
        print(f"  service {service}: {state}")
        if state != "active":
            problems.append(f"{service} is {state}")
    target = next((line.split()[1] for line in serial.splitlines()
                   if line.startswith("TAZUVI-DEFAULT-TARGET ")), "missing")
    print(f"  starts into: {target}")
    if target != "graphical.target":
        problems.append(f"starts into {target}, not the desktop")
    if problems:
        sys.exit("install test failed:\n  " + "\n  ".join(problems))
    print("\nInstall test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
