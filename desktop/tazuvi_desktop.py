#!/usr/bin/env python3
"""Tazuvi Desktop: hardens an Ubuntu 24.04 (or Debian-family) computer and
checks how well it is protected.

    tazuvi-desktop apply [--ledger PATH] [--dry-run] [--root DIR]
    tazuvi-desktop check [--root DIR] [--json]
    tazuvi-desktop --version

Installed from the tazuvi-desktop package it runs as `tazuvi-desktop`; from
a copy of the source code, run `python3 desktop/tazuvi_desktop.py`.

`apply` copies the settings in overlay/ into place, removes crash and usage
reporting packages, turns on the firewall and the privacy ledger (from the
tazuvi-ledger package, or a ledger you built and pass with --ledger). `check`
reads the system and reports each protection as pass, fail or unknown.

--root points both commands at another directory instead of the running
system (used by the tests, or to prepare a disk image). Commands such as
apt-get only run against the running system.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

__version__ = "0.1.0"

HERE = Path(__file__).resolve().parent
OVERLAY = HERE / "overlay"
LEDGER_UNIT = "tazuvi-ledger.service"
# The ledger's service file: next to this tool in a source checkout, or where
# the tazuvi-ledger package installed it.
LEDGER_UNIT_SOURCES = [HERE.parent / "services/ledger" / LEDGER_UNIT,
                       Path("/usr/lib/systemd/system") / LEDGER_UNIT]
SYSCTL_FILE = OVERLAY / "etc/sysctl.d/99-tazuvi.conf"

# Packages that report crashes or usage back to a server.
TELEMETRY = ["apport", "apport-gtk", "whoopsie", "ubuntu-report", "popularity-contest", "kerneloops"]
INSTALL = ["nftables", "unattended-upgrades", "apparmor"]
# Services and the systemd target that starts them.
SERVICES = {"nftables.service": "sysinit.target", LEDGER_UNIT: "multi-user.target"}
SECURE_BOOT_VAR = "sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"


def wanted_sysctls():
    """The kernel settings Tazuvi Desktop sets, as {key: value}."""
    values = {}
    for line in SYSCTL_FILE.read_text().splitlines():
        line = line.split("#", 1)[0].strip()
        if "=" in line:
            key, value = (part.strip() for part in line.split("=", 1))
            values[key] = value
    return values


def root_is_encrypted(root):
    """Whether the device holding / is encrypted with dm-crypt (LUKS).

    Follows the device under / down through LVM and the like to the disk,
    looking for a dm-crypt layer. Returns None when that can't be read.
    """
    try:
        mounts = (root / "proc/self/mounts").read_text().splitlines()
    except OSError:
        return None
    device = next((line.split()[0] for line in mounts if len(line.split()) > 1 and line.split()[1] == "/"), None)
    if not device or not device.startswith("/dev/"):
        return None
    name = Path(os.path.realpath(root / device.lstrip("/"))).name
    blocks = root / "sys/class/block"
    if not (blocks / name).exists():
        return None
    seen, todo = set(), [name]
    while todo:
        current = todo.pop()
        if current in seen:
            continue
        seen.add(current)
        uuid = blocks / current / "dm/uuid"
        if uuid.exists() and uuid.read_text().startswith("CRYPT-"):
            return True
        slaves = blocks / current / "slaves"
        if slaves.is_dir():
            todo.extend(p.name for p in slaves.iterdir())
    return False


def installed_packages(root):
    """Names of installed packages, read from dpkg's status file."""
    status = root / "var/lib/dpkg/status"
    installed, name = set(), None
    if not status.exists():
        return None
    for line in status.read_text(errors="replace").splitlines():
        if line.startswith("Package: "):
            name = line[9:].strip()
        elif line.startswith("Status: ") and line.endswith(" installed") and name:
            installed.add(name)
    return installed


# ---- apply -----------------------------------------------------------------

def apply(root, ledger, dry_run):
    live = root == Path("/")
    if live and not dry_run and os.geteuid() != 0:
        sys.exit("apply needs to run as root (try sudo), or use --dry-run")
    steps = []

    for source in sorted(p for p in OVERLAY.rglob("*") if p.is_file()):
        relative = source.relative_to(OVERLAY)
        mode = 0o755 if relative == Path("etc/nftables.conf") else 0o644
        steps.append((f"install /{relative}", lambda s=source, d=root / relative, m=mode: copy(s, d, m)))
    if ledger:
        binary = root / "usr/local/bin/tazuvi-ledger"
        steps.append(("install /usr/local/bin/tazuvi-ledger", lambda: copy(Path(ledger), binary, 0o755)))
        steps.append((f"install /etc/systemd/system/{LEDGER_UNIT}", lambda: install_ledger_unit(root)))
    has_ledger = bool(ledger) or (root / "usr/bin/tazuvi-ledger").exists() \
        or (root / "usr/local/bin/tazuvi-ledger").exists()
    for service, target in SERVICES.items():
        if service == LEDGER_UNIT and not has_ledger:
            print("privacy ledger not installed: install the tazuvi-ledger package, or pass --ledger")
            continue
        steps.append((f"enable {service}", lambda s=service, t=target: enable(root, s, t)))
    if live:
        steps.append(("remove reporting packages", lambda: run(["apt-get", "purge", "-y", *TELEMETRY])))
        steps.append(("install protection packages", lambda: run(["apt-get", "install", "-y", *INSTALL])))
    if live and not Path("/run/systemd/system").is_dir():
        # In an installer or a container: everything starts at the next boot.
        print("systemd is not running here: the protections start at the next boot.")
    elif live:
        steps.append(("load kernel settings", lambda: run(["sysctl", "--system"])))
        steps.append(("start the firewall", lambda: run(["systemctl", "restart", "nftables"])))
        steps.append(("reload NetworkManager", lambda: run(["systemctl", "try-reload-or-restart", "NetworkManager"])))
        if has_ledger:
            steps.append(("start the privacy ledger", lambda: run(["systemctl", "daemon-reload"])
                          or run(["systemctl", "restart", "tazuvi-ledger"])))
    for name, action in steps:
        print(("would " if dry_run else "") + name)
        if not dry_run:
            action()
    if not live:
        print(f"Package and service commands skipped: {root} is not the running system.")
    return 0


def copy(source, destination, mode):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(mode)


def install_ledger_unit(root):
    """Installs the ledger's service file for a ledger in /usr/local/bin."""
    source = next((p for p in LEDGER_UNIT_SOURCES if p.exists()), None)
    if source is None:
        sys.exit(f"cannot find {LEDGER_UNIT}")
    text = source.read_text().replace("/usr/bin/tazuvi-ledger", "/usr/local/bin/tazuvi-ledger")
    destination = root / "etc/systemd/system" / LEDGER_UNIT
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(text)
    destination.chmod(0o644)


def enable(root, service, target):
    """Same as `systemctl enable`: a link in the target's .wants folder."""
    wants = root / "etc/systemd/system" / f"{target}.wants"
    wants.mkdir(parents=True, exist_ok=True)
    link = wants / service
    unit = Path("/etc/systemd/system") / service
    if not (root / unit.relative_to("/")).exists():
        unit = Path("/lib/systemd/system") / service
    if link.is_symlink() or link.exists():
        link.unlink()
    link.symlink_to(unit)


def run(command):
    subprocess.run(command, check=True)


# ---- check -----------------------------------------------------------------

@dataclass
class Result:
    name: str
    state: str  # "pass", "fail" or "unknown"
    detail: str


def check(root):
    results = []
    add = lambda name, ok, detail: results.append(Result(name, "pass" if ok else "fail", detail))
    unknown = lambda name, detail: results.append(Result(name, "unknown", detail))

    # Kernel settings, as the running kernel reports them.
    wrong, missing = [], []
    for key, value in wanted_sysctls().items():
        path = root / "proc/sys" / key.replace(".", "/")
        if not path.exists():
            missing.append(key)
        elif path.read_text().split() != value.split():
            wrong.append(key)
    if wrong:
        more = f" and {len(wrong) - 3} more" if len(wrong) > 3 else ""
        add("Kernel hardening settings", False, "not set: " + ", ".join(wrong[:3]) + more)
    elif missing and len(missing) == len(wanted_sysctls()):
        unknown("Kernel hardening settings", "can't read kernel settings")
    else:
        add("Kernel hardening settings", True, f"{len(wanted_sysctls()) - len(missing)} settings in force")

    # Firewall: rules that drop incoming traffic, started at boot.
    rules = root / "etc/nftables.conf"
    text = rules.read_text() if rules.exists() else ""
    enabled = (root / "etc/systemd/system/sysinit.target.wants/nftables.service").is_symlink()
    add("Firewall blocks incoming connections",
        "hook input" in text and "policy drop" in text and enabled,
        "on at boot" if enabled else "the nftables service isn't enabled")

    # Disk encryption: the system's own files must sit on an encrypted
    # device. Where that can't be read (a container), fall back to
    # /etc/crypttab.
    encrypted = root_is_encrypted(root)
    if encrypted is None:
        crypttab = root / "etc/crypttab"
        entries = [l for l in crypttab.read_text().splitlines()
                   if l.strip() and not l.lstrip().startswith("#")] if crypttab.exists() else []
        add("Disk is encrypted", bool(entries),
            f"{len(entries)} encrypted volume(s) in /etc/crypttab" if entries
            else "no encrypted volumes in /etc/crypttab")
    else:
        add("Disk is encrypted", encrypted,
            "the system disk is encrypted (LUKS)" if encrypted else "the system disk is not encrypted")

    # Secure Boot: the firmware variable's last byte is 1 when it is on.
    var = root / SECURE_BOOT_VAR
    if not (root / "sys/firmware/efi").exists():
        unknown("Secure Boot is on", "not started with UEFI firmware")
    elif not var.exists():
        add("Secure Boot is on", False, "the firmware has no Secure Boot setting")
    else:
        add("Secure Boot is on", var.read_bytes()[-1:] == b"\x01", "set in the firmware")

    apparmor = root / "sys/module/apparmor/parameters/enabled"
    if apparmor.exists():
        add("AppArmor app confinement is on", apparmor.read_text().strip() == "Y", "kernel module")
    else:
        unknown("AppArmor app confinement is on", "can't read the AppArmor module state")

    packages = installed_packages(root)
    if packages is None:
        unknown("No crash or usage reporting", "not a Debian-family system")
        unknown("Security updates install themselves", "not a Debian-family system")
    else:
        reporting = sorted(set(TELEMETRY) & packages)
        add("No crash or usage reporting", not reporting,
            "installed: " + ", ".join(reporting) if reporting else "none installed")
        auto = root / "etc/apt/apt.conf.d/20auto-upgrades"
        on = auto.exists() and 'Unattended-Upgrade "1"' in auto.read_text()
        add("Security updates install themselves", on and "unattended-upgrades" in packages,
            "daily" if on else "automatic upgrades are off")
        if "openssh-server" in packages:
            config = "\n".join(p.read_text() for p in sorted((root / "etc/ssh/sshd_config.d").glob("*.conf")))
            add("SSH: no root login, keys only",
                "PermitRootLogin no" in config and "PasswordAuthentication no" in config, "SSH server installed")
        else:
            add("SSH: no root login, keys only", True, "no SSH server installed")

    network = root / "etc/NetworkManager/conf.d/90-tazuvi-privacy.conf"
    add("Wi-Fi address randomized, no connectivity pings",
        network.exists() and "enabled=false" in network.read_text(), "NetworkManager settings")

    add("Privacy ledger records connections",
        (root / "etc/systemd/system/multi-user.target.wants/tazuvi-ledger.service").is_symlink(),
        "tazuvi-ledger service")
    return results


def print_report(results):
    marks = {"pass": "pass   ", "fail": "FAIL   ", "unknown": "unknown"}
    width = max(len(r.name) for r in results)
    for r in results:
        print(f"  {marks[r.state]}  {r.name:<{width}}  {r.detail}")
    passed = sum(r.state == "pass" for r in results)
    print(f"\n{passed} of {len(results)} protections in place.")


def main(argv=None):
    parser = argparse.ArgumentParser(prog="tazuvi-desktop", description=__doc__.split("\n\n")[0])
    parser.add_argument("--version", action="version", version=f"tazuvi-desktop {__version__}")
    sub = parser.add_subparsers(dest="command", required=True)
    a = sub.add_parser("apply", help="harden this computer")
    a.add_argument("--ledger", help="path to a built tazuvi-ledger to install")
    a.add_argument("--dry-run", action="store_true", help="only show what would change")
    a.add_argument("--root", default="/", help="work on this directory instead of the running system")
    c = sub.add_parser("check", help="report how well this computer is protected")
    c.add_argument("--root", default="/", help="check this directory instead of the running system")
    c.add_argument("--json", action="store_true", help="print the results as JSON")
    args = parser.parse_args(argv)
    root = Path(args.root)

    if args.command == "apply":
        return apply(root, args.ledger, args.dry_run)
    results = check(root)
    if args.json:
        print(json.dumps([r.__dict__ for r in results], indent=2))
    else:
        print_report(results)
    return 1 if any(r.state == "fail" for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
