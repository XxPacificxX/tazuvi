"""Tests for tazuvi_desktop.py, run against made-up system folders.

    python3 -m unittest discover -s desktop/tests -v
"""

import contextlib
import io
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import tazuvi_desktop as td  # noqa: E402


def write(root, relative, text, mode="w"):
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, mode) as f:
        f.write(text)
    return path


def dpkg_status(*packages):
    return "".join(f"Package: {p}\nStatus: install ok installed\n\n" for p in packages)


def quiet(fn, *args):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = fn(*args)
    return code, out.getvalue()


class ConfigFiles(unittest.TestCase):
    def test_sysctl_file_has_only_valid_settings(self):
        settings = td.wanted_sysctls()
        self.assertGreaterEqual(len(settings), 25)
        for key, value in settings.items():
            self.assertRegex(key, r"^[a-z0-9_]+(\.[a-z0-9_]+)+$")
            self.assertRegex(value, r"^-?\d+$")

    def test_kernel_settings_are_read_after_ubuntus_own(self):
        # systemd-sysctl reads every folder's files in name order and the
        # last value wins; Ubuntu ships its own 99-protect-links.conf.
        ubuntu = ["10-kernel-hardening.conf", "50-default.conf", "99-protect-links.conf", "99-sysctl.conf"]
        self.assertEqual(sorted([*ubuntu, td.SYSCTL_FILE.name])[-1], td.SYSCTL_FILE.name)

    def test_firewall_drops_incoming_and_forwarded_traffic(self):
        rules = (td.OVERLAY / "etc/nftables.conf").read_text()
        self.assertIn("type filter hook input priority filter; policy drop;", rules)
        self.assertIn("type filter hook forward priority filter; policy drop;", rules)
        self.assertIn("ct state established,related accept", rules)

    def test_ledger_service_is_locked_down(self):
        unit = td.LEDGER_UNIT_SOURCES[0].read_text()
        for setting in ["NoNewPrivileges=yes", "ProtectSystem=strict", "IPAddressDeny=any",
                        "RestrictAddressFamilies=AF_UNIX", "MemoryDenyWriteExecute=yes"]:
            self.assertIn(setting, unit)


class Apply(unittest.TestCase):
    def test_apply_to_another_folder_installs_files_and_enables_services(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ledger = write(root, "build/tazuvi-ledger", "#!/bin/sh\n")
            code, out = quiet(td.apply, root, str(ledger), False)
            self.assertEqual(code, 0)
            self.assertIn("skipped", out)
            self.assertTrue((root / "etc/sysctl.d/99-tazuvi.conf").exists())
            self.assertEqual((root / "etc/nftables.conf").stat().st_mode & 0o777, 0o755)
            self.assertEqual((root / "usr/local/bin/tazuvi-ledger").stat().st_mode & 0o777, 0o755)
            unit = (root / "etc/systemd/system/tazuvi-ledger.service").read_text()
            self.assertIn("ExecStart=/usr/local/bin/tazuvi-ledger watch", unit)
            link = root / "etc/systemd/system/multi-user.target.wants/tazuvi-ledger.service"
            self.assertEqual(str(link.readlink()), "/etc/systemd/system/tazuvi-ledger.service")
            self.assertTrue((root / "etc/systemd/system/sysinit.target.wants/nftables.service").is_symlink())
            # Running it twice is safe.
            self.assertEqual(quiet(td.apply, root, str(ledger), False)[0], 0)

    def test_ledger_from_the_package_is_enabled_where_it_was_installed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root, "usr/bin/tazuvi-ledger", "#!/bin/sh\n")
            write(root, "lib/systemd/system/tazuvi-ledger.service", "[Service]\n")
            self.assertEqual(quiet(td.apply, root, None, False)[0], 0)
            self.assertFalse((root / "etc/systemd/system/tazuvi-ledger.service").exists())
            link = root / "etc/systemd/system/multi-user.target.wants/tazuvi-ledger.service"
            self.assertEqual(str(link.readlink()), "/lib/systemd/system/tazuvi-ledger.service")

    def test_without_a_ledger_it_says_so_and_skips_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            code, out = quiet(td.apply, root, None, False)
            self.assertEqual(code, 0)
            self.assertIn("privacy ledger not installed", out)
            self.assertFalse((root / "etc/systemd/system/multi-user.target.wants").exists())

    def test_dry_run_changes_nothing(self):
        with tempfile.TemporaryDirectory() as tmp:
            code, out = quiet(td.apply, Path(tmp), None, True)
            self.assertEqual(code, 0)
            self.assertIn("would install /etc/nftables.conf", out)
            self.assertEqual(list(Path(tmp).iterdir()), [])


def block_chain(root, encrypted):
    """/ on LVM, on top of LUKS (dm-0) or straight on a partition."""
    write(root, "proc/self/mounts", "/dev/mapper/vg-root / ext4 rw 0 0\nproc /proc proc rw 0 0\n")
    (root / "dev/mapper").mkdir(parents=True, exist_ok=True)
    link = root / "dev/mapper/vg-root"
    if link.is_symlink():
        link.unlink()
    link.symlink_to("../dm-1")
    blocks = root / "sys/class/block"
    shutil.rmtree(blocks / "dm-1/slaves", ignore_errors=True)
    for name in ["dm-0", "dm-1", "vda3"]:
        (blocks / name / "slaves").mkdir(parents=True, exist_ok=True)
    write(root, "sys/class/block/dm-1/dm/uuid", "LVM-abc\n")
    lower = "dm-0" if encrypted else "vda3"
    (blocks / "dm-1/slaves" / lower).mkdir(exist_ok=True)
    write(root, "sys/class/block/dm-0/dm/uuid", "CRYPT-LUKS2-0123-dm_crypt-0\n")
    (blocks / "dm-0/slaves/vda3").mkdir(exist_ok=True)


def hardened_root(root):
    """A made-up computer with every protection in place."""
    td.apply(root, None, False)
    td.enable(root, "tazuvi-ledger.service", "multi-user.target")
    for key, value in td.wanted_sysctls().items():
        write(root, "proc/sys/" + key.replace(".", "/"), value + "\n")
    write(root, "etc/crypttab", "dm_crypt-0 UUID=1234 none luks\n")
    block_chain(root, encrypted=True)
    write(root, td.SECURE_BOOT_VAR, b"\x06\x00\x00\x00\x01", "wb")
    write(root, "sys/module/apparmor/parameters/enabled", "Y\n")
    write(root, "var/lib/dpkg/status", dpkg_status("bash", "nftables", "unattended-upgrades", "openssh-server"))


class Check(unittest.TestCase):
    def results(self, root):
        return {r.name: r for r in td.check(root)}

    def test_fully_hardened_computer_passes_everything(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with contextlib.redirect_stdout(io.StringIO()):
                hardened_root(root)
            results = self.results(root)
            failing = {n: r.detail for n, r in results.items() if r.state != "pass"}
            self.assertEqual(failing, {})
            self.assertEqual(quiet(td.main, ["check", "--root", tmp])[0], 0)

    def test_weaknesses_are_reported_and_fail_the_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with contextlib.redirect_stdout(io.StringIO()):
                hardened_root(root)
            write(root, "proc/sys/kernel/kptr_restrict", "0\n")
            write(root, "etc/crypttab", "# nothing here\n")
            block_chain(root, encrypted=False)
            write(root, td.SECURE_BOOT_VAR, b"\x06\x00\x00\x00\x00", "wb")
            write(root, "var/lib/dpkg/status", dpkg_status("whoopsie", "unattended-upgrades"))
            (root / "etc/ssh/sshd_config.d/90-tazuvi.conf").unlink()
            results = self.results(root)
            for name in ["Kernel hardening settings", "Disk is encrypted", "Secure Boot is on",
                         "No crash or usage reporting"]:
                self.assertEqual(results[name].state, "fail", name)
            self.assertIn("kernel.kptr_restrict", results["Kernel hardening settings"].detail)
            self.assertIn("whoopsie", results["No crash or usage reporting"].detail)
            code, out = quiet(td.main, ["check", "--root", tmp, "--json"])
            self.assertEqual(code, 1)
            self.assertEqual(len(json.loads(out)), len(results))

    def test_disk_encryption_is_read_from_the_device_under_the_system(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            block_chain(root, encrypted=True)
            self.assertTrue(td.root_is_encrypted(root))
            self.assertEqual(self.results(root)["Disk is encrypted"].state, "pass")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            block_chain(root, encrypted=False)
            # An encrypted USB stick in crypttab doesn't make the system disk encrypted.
            write(root, "etc/crypttab", "usb UUID=99 none luks,noauto\n")
            self.assertFalse(td.root_is_encrypted(root))
            self.assertEqual(self.results(root)["Disk is encrypted"].state, "fail")

    def test_unreadable_facts_are_unknown_not_failures(self):
        with tempfile.TemporaryDirectory() as tmp:
            results = self.results(Path(tmp))
            self.assertEqual(results["Secure Boot is on"].state, "unknown")
            self.assertEqual(results["AppArmor app confinement is on"].state, "unknown")
            self.assertEqual(results["No crash or usage reporting"].state, "unknown")


if __name__ == "__main__":
    unittest.main()
