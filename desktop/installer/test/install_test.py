#!/usr/bin/env python3
"""Installs Tazuvi Desktop on a fresh virtual computer and checks the result.

    python3 desktop/installer/test/install_test.py build/tazuvi-desktop-test-amd64.iso

The virtual computer starts with UEFI firmware and Secure Boot on, like a
new laptop. The test installer erases its empty disk, encrypts it with a
passphrase, installs Ubuntu's desktop and the Tazuvi packages, and powers
off. The computer then starts from its disk. At the passphrase prompt the
test first types a wrong passphrase, which must be refused, then the right
one. A one-time service reports `tazuvi-desktop check` on the serial port,
and every protection must pass.

Afterwards the test reads the raw disk image from outside, as a thief with
the disk would: a random marker the installer wrote inside the encrypted
part must not be found, while text from the unencrypted start-up partition
must be, which shows the search itself works.

Needs qemu-system-x86_64 and the ovmf firmware. It uses KVM when it can;
without it the install takes hours instead of minutes.
"""

import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time
from pathlib import Path

FIRMWARE = Path("/usr/share/OVMF/OVMF_CODE_4M.secboot.fd")
# Firmware settings with Microsoft's keys enrolled, as on retail laptops.
FIRMWARE_VARS = Path("/usr/share/OVMF/OVMF_VARS_4M.ms.fd")
PASSPHRASE = "tazuvi-test-passphrase"  # as in autoinstall-test.yaml
WRONG_PASSPHRASE = "not-the-passphrase"
PROMPT = "Please unlock disk"
EXPECTED_SERVICES = ["tazuvi-ledger", "nftables", "gdm"]
# Always in the unencrypted start-up partition's boot menu (/boot/grub/grub.cfg).
PLAINTEXT_CONTROL = b"### BEGIN /etc/grub.d/10_linux ###"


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

    def machine(serial, extra):
        return ["qemu-system-x86_64",
                "-machine", f"q35,smm=on,accel={'kvm' if kvm else 'tcg'}",
                "-cpu", "host" if kvm else "max", "-m", "4096", "-smp", "2",
                "-global", "driver=cfi.pflash01,property=secure,value=on",
                "-drive", f"if=pflash,format=raw,unit=0,file={FIRMWARE},readonly=on",
                "-drive", f"if=pflash,format=raw,unit=1,file={firmware_vars}",
                "-drive", f"file={disk},if=virtio,format=qcow2",
                "-netdev", "user,id=net0", "-device", "virtio-net-pci,netdev=net0",
                "-display", "none", *serial, "-no-reboot", *extra]

    install_log = work / "install-serial.log"
    print("Installing from the test installer (powers off when done)...", flush=True)
    start = time.monotonic()
    run_until_off(machine(["-serial", f"file:{install_log}"], ["-cdrom", str(iso)]),
                  90 * 60, install_log)
    print(f"Install finished in {(time.monotonic() - start) / 60:.0f} minutes.", flush=True)

    boot_log = work / "first-boot-serial.log"
    print("Starting the installed computer and unlocking its disk...", flush=True)
    sock = work / "serial.sock"
    serial = ["-chardev", f"socket,id=serial0,path={sock},server=on,wait=off", "-serial", "chardev:serial0"]
    unlock = boot_and_unlock(machine(serial, []), sock, boot_log, 20 * 60)
    report = boot_log.read_text(errors="replace")
    return verify(report, unlock, disk)


def run_until_off(command, timeout, log):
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


def boot_and_unlock(command, sock_path, log, timeout):
    """Starts the computer, answers the passphrase prompts, records the serial port."""
    process = subprocess.Popen(command)
    deadline = time.monotonic() + timeout
    conn = None
    while conn is None:
        try:
            conn = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            conn.connect(str(sock_path))
        except OSError:
            conn = None
            if process.poll() is not None or time.monotonic() > deadline:
                sys.exit("could not reach the virtual computer's serial port")
            time.sleep(0.2)
    conn.settimeout(1)
    unlock = {"prompts": 0, "wrong_refused": False}
    carry = ""
    with open(log, "w") as out:
        while process.poll() is None:
            if time.monotonic() > deadline:
                process.kill()
                show_tail(log)
                sys.exit(f"the installed computer was still running after {timeout // 60} minutes")
            try:
                data = conn.recv(65536)
            except socket.timeout:
                continue
            except OSError:
                break
            if not data:
                break
            text = data.decode(errors="replace")
            out.write(text)
            out.flush()
            # Count prompts, including one split across two reads.
            window = carry + text
            carry = window[-(len(PROMPT) - 1):]
            for _ in range(window.count(PROMPT)):
                unlock["prompts"] += 1
                time.sleep(1)
                if unlock["prompts"] == 1:
                    conn.sendall(WRONG_PASSPHRASE.encode() + b"\r")
                else:
                    # Asked again: the wrong passphrase was refused.
                    unlock["wrong_refused"] = True
                    conn.sendall(PASSPHRASE.encode() + b"\r")
    process.wait(timeout=60)
    conn.close()
    return unlock


def show_tail(log):
    if Path(log).exists():
        lines = Path(log).read_text(errors="replace").splitlines()
        print("\n".join(["--- last lines of " + Path(log).name, *lines[-60:]]))


def found_in_disk(disk, needle):
    """Whether these bytes appear anywhere in the raw disk image."""
    overlap = len(needle) - 1
    tail = b""
    with open(disk, "rb") as f:
        for block in iter(lambda: f.read(64 << 20), b""):
            if needle in tail + block:
                return True
            tail = block[-overlap:]
    return False


def verify(serial, unlock, disk):
    if "TAZUVI-TEST-DONE" not in serial:
        print(serial[-4000:])
        sys.exit("the installed computer never reported its protections")
    report = serial.split("TAZUVI-CHECK-BEGIN", 1)[1].split("TAZUVI-CHECK-END", 1)[0]
    results = json.loads(report[report.index("["):report.rindex("]") + 1])
    problems = []

    def line_value(prefix):
        return next((line[len(prefix):].strip() for line in serial.splitlines()
                     if line.startswith(prefix)), "missing")

    print("\nProtections on the newly installed computer:")
    for r in results:
        print(f"  {r['state']:8} {r['name']:48} {r['detail']}")
        if r["state"] != "pass":
            problems.append(f"{r['name']}: {r['state']} ({r['detail']})")
    for service in EXPECTED_SERVICES:
        state = line_value(f"TAZUVI-SERVICE {service} ")
        print(f"  service {service}: {state}")
        if state != "active":
            problems.append(f"{service} is {state}")
    target = line_value("TAZUVI-DEFAULT-TARGET ")
    print(f"  starts into: {target}")
    if target != "graphical.target":
        problems.append(f"starts into {target}, not the desktop")

    print("\nDisk encryption:")
    print(f"  passphrase prompts at start-up: {unlock['prompts']}")
    print(f"  wrong passphrase refused: {'yes' if unlock['wrong_refused'] else 'no'}")
    if unlock["prompts"] < 2 or not unlock["wrong_refused"]:
        problems.append("the disk did not ask for its passphrase again after a wrong one")
    layers = line_value("TAZUVI-ROOT-LAYERS ").split()
    print(f"  layers under the system's files: {' > '.join(layers)}")
    if "crypt" not in layers:
        problems.append("the system's files are not on an encrypted layer")
    canary = line_value("TAZUVI-CANARY ")
    if not re.fullmatch(r"[0-9a-f]{48}", canary):
        problems.append(f"the installer's marker inside the disk is {canary}")
    else:
        leaked = found_in_disk(disk, canary.encode())
        control = found_in_disk(disk, PLAINTEXT_CONTROL)
        print(f"  marker readable in the raw disk image: {'YES' if leaked else 'no'}")
        print(f"  unencrypted start-up files readable (shows the search works): {'yes' if control else 'NO'}")
        if leaked:
            problems.append("data inside the encrypted disk is readable in the raw disk image")
        if not control:
            problems.append("the raw disk search found nothing, so it proves nothing")

    if problems:
        sys.exit("\ninstall test failed:\n  " + "\n  ".join(problems))
    print("\nInstall test passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
