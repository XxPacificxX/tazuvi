#!/usr/bin/env python3
"""Builds the Tazuvi Desktop installer: Ubuntu 24.04 LTS's own installer with
the Tazuvi settings and packages added.

    python3 tools/package.py ledger desktop
    python3 desktop/installer/build_installer.py --debs dist

    --iso FILE   start from this Ubuntu 24.04 server installer instead of
                 downloading the newest one
    --out FILE   where to write it (default build/tazuvi-desktop-VERSION-amd64.iso)
    --test       the automated test installer: asks nothing and ERASES THE
                 FIRST DISK, so only ever use it in a virtual machine

Ubuntu's installer is checked against Ubuntu's signed checksums before use.
Its offline package store (/pool, about 1.6 GB of kernels, firmware and
drivers for installing without internet) is left out: Tazuvi Desktop's
installer downloads the desktop from Ubuntu anyway, and this keeps the
installer under GitHub's 2 GiB limit for release files, so it can be
downloaded from the releases page.
Needs curl, xorriso, gpgv and Ubuntu's archive keyring (the ubuntu-keyring
package, part of every Ubuntu).

Write the result to a USB stick with balenaEtcher or Rufus (DD mode), or
`sudo dd if=FILE of=/dev/sdX bs=4M status=progress`, and start the computer
from it.
"""

import argparse
import hashlib
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
VERSION = (ROOT / "VERSION").read_text().strip()
UBUNTU = "https://releases.ubuntu.com/24.04"
KEYRING = Path("/usr/share/keyrings/ubuntu-archive-keyring.gpg")
ISO_NAME = re.compile(r"ubuntu-24\.04(?:\.(\d+))?-live-server-amd64\.iso")
PACKAGES = ["tazuvi-ledger", "tazuvi-desktop"]
# GitHub's limit for a release file (2 GiB).
RELEASE_FILE_LIMIT = 2 * 1024 ** 3
# Files only the automated test installer carries (see test/autoinstall-test.yaml).
TEST_FILES = ["tazuvi-install-test.service", "tazuvi-install-report", "99-tazuvi-test-serial.cfg"]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--debs", required=True, help="folder with the tazuvi-*.deb packages")
    parser.add_argument("--iso", help="Ubuntu 24.04 live server installer to start from")
    parser.add_argument("--out", help="the installer to write")
    parser.add_argument("--test", action="store_true",
                        help="build the automated test installer (erases the disk without asking)")
    args = parser.parse_args()
    for tool in ["curl", "xorriso", "gpgv"]:
        if not shutil.which(tool):
            sys.exit(f"needs {tool}: sudo apt install {tool}")

    debs = find_debs(Path(args.debs))
    kind = "test" if args.test else VERSION
    out = Path(args.out) if args.out else ROOT / f"build/tazuvi-desktop-{kind}-amd64.iso"
    out.parent.mkdir(parents=True, exist_ok=True)
    cache = ROOT / "build/ubuntu"
    cache.mkdir(parents=True, exist_ok=True)

    sums = verified_checksums(cache)
    if args.iso:
        iso = Path(args.iso)
        if iso.name not in sums:
            sys.exit(f"{iso.name} is not in Ubuntu's 24.04 checksums: use a 24.04 live server installer")
    else:
        iso = cache / newest(sums)
        if not iso.exists() or sha256(iso) != sums[iso.name]:
            print(f"Downloading {iso.name} from Ubuntu", flush=True)
            run(["curl", "-fL", "--retry", "3", "-o", iso, f"{UBUNTU}/{iso.name}"])
    print(f"Checking {iso.name} against Ubuntu's signed checksums", flush=True)
    if sha256(iso) != sums[iso.name]:
        sys.exit(f"{iso} does not match Ubuntu's checksum: delete it and try again")

    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        grub = tmp / "grub.cfg"
        run(["xorriso", "-osirrox", "on", "-indev", iso, "-extract", "/boot/grub/grub.cfg", grub],
            quiet=True)
        grub.chmod(0o644)
        grub.write_text(tazuvi_menu(grub.read_text(), args.test))

        payload = tmp / "tazuvi"
        payload.mkdir()
        for deb in debs:
            shutil.copy(deb, payload)
        shutil.copy(HERE / "01-network-manager-all.yaml", payload)
        config = HERE / ("test/autoinstall-test.yaml" if args.test else "autoinstall.yaml")
        if args.test:
            (payload / "test").mkdir()
            for name in TEST_FILES:
                shutil.copy(HERE / "test" / name, payload / "test")

        # Ubuntu's start-up integrity check reads md5sum.txt: list the changed
        # boot menu and the added files so it passes.
        md5sums = tmp / "md5sum.txt"
        run(["xorriso", "-osirrox", "on", "-indev", iso, "-extract", "/md5sum.txt", md5sums],
            quiet=True)
        md5sums.chmod(0o644)
        added = {"./boot/grub/grub.cfg": grub, "./autoinstall.yaml": config}
        added.update({f"./tazuvi/{p.relative_to(payload)}": p
                      for p in sorted(payload.rglob("*")) if p.is_file()})
        lines = [line for line in md5sums.read_text().splitlines()
                 if line.split("  ", 1)[-1] not in added
                 and not line.split("  ", 1)[-1].startswith("./pool/")]
        lines += [f"{hashlib.md5(path.read_bytes()).hexdigest()}  {name}" for name, path in added.items()]
        md5sums.write_text("\n".join(lines) + "\n")

        if out.exists():
            out.unlink()
        print(f"Writing {out}", flush=True)
        run(["xorriso", "-indev", iso, "-outdev", out,
             "-map", grub, "/boot/grub/grub.cfg",
             "-map", config, "/autoinstall.yaml",
             "-map", payload, "/tazuvi",
             "-map", md5sums, "/md5sum.txt",
             # Leave out the offline package store. The package lists in
             # /dists stay, signed by Ubuntu: apt gets the files from
             # Ubuntu's servers instead.
             "-rm_r", "/pool", "--",
             "-boot_image", "any", "replay"], quiet=True)

    size = out.stat().st_size
    if size >= RELEASE_FILE_LIMIT:
        sys.exit(f"{out} is {size / 1024 ** 3:.2f} GiB, over GitHub's 2 GiB limit for release files")
    digest = sha256(out)
    out.with_name(out.name + ".sha256").write_text(f"{digest}  {out.name}\n")
    print(f"\nTazuvi Desktop installer: {out} ({size / 1024 ** 3:.2f} GiB)\nSHA-256: {digest}")
    return 0


def find_debs(folder):
    debs = []
    for name in PACKAGES:
        matches = sorted(folder.glob(f"{name}_{VERSION}_*.deb"))
        matches = [m for m in matches if m.name.endswith(("_amd64.deb", "_all.deb"))]
        if not matches:
            sys.exit(f"no {name}_{VERSION} package for amd64 in {folder}: "
                     f"run python3 tools/package.py ledger desktop")
        debs.append(matches[-1])
    return debs


def verified_checksums(cache):
    """Ubuntu's SHA256SUMS for 24.04, after checking Ubuntu's signature on it."""
    sums, signature = cache / "SHA256SUMS", cache / "SHA256SUMS.gpg"
    run(["curl", "-fsSL", "--retry", "3", "-o", sums, f"{UBUNTU}/SHA256SUMS",
         "-o", signature, f"{UBUNTU}/SHA256SUMS.gpg"])
    if not KEYRING.exists():
        sys.exit(f"needs Ubuntu's keyring at {KEYRING}: sudo apt install ubuntu-keyring")
    check = subprocess.run(["gpgv", "--keyring", str(KEYRING), str(signature), str(sums)],
                           capture_output=True, text=True)
    if check.returncode != 0:
        sys.exit("Ubuntu's checksum file failed its signature check:\n" + check.stderr)
    result = {}
    for line in sums.read_text().splitlines():
        digest, _, name = line.partition(" ")
        result[name.lstrip("*")] = digest
    return result


def newest(sums):
    """The newest 24.04 point release of the live server installer."""
    names = [n for n in sums if ISO_NAME.fullmatch(n)]
    if not names:
        sys.exit("Ubuntu's checksums list no 24.04 live server installer")
    return max(names, key=lambda n: int(ISO_NAME.fullmatch(n).group(1) or 0))


def tazuvi_menu(grub, test):
    """Ubuntu's boot menu with an "Install Tazuvi Desktop" entry first.

    The entry starts the installer with the newest hardware support kernel
    when the image has one, and turns on the automatic install. The disk
    and the first account are still asked for, unless this is the test
    installer.
    """
    entries = re.findall(r'menuentry "[^"]*" \{.*?\n\}\n', grub, flags=re.S)
    if not entries:
        sys.exit("unexpected boot menu in Ubuntu's installer")
    base = next((e for e in entries if "hwe-vmlinuz" in e), entries[0])
    options = "autoinstall" + (" console=tty0 console=ttyS0,115200" if test else "")
    title = "Install Tazuvi Desktop" + (" (automated test: erases the disk)" if test else f" {VERSION}")
    entry = re.sub(r'menuentry "[^"]*"', f'menuentry "{title}"', base, count=1)
    entry, count = re.subn(r"(\n\s*linux\s+\S+)(.*?)---", rf"\1 {options} ---", entry, count=1)
    if count != 1:
        sys.exit("unexpected boot entry in Ubuntu's installer")
    grub = grub.replace(entries[0], entry + entries[0], 1)
    grub = re.sub(r"set timeout=\d+", f"set timeout={1 if test else 10}", grub, count=1)
    return grub


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def run(command, quiet=False):
    result = subprocess.run([str(c) for c in command], capture_output=quiet, text=True)
    if result.returncode != 0:
        if quiet:
            sys.stderr.write(result.stdout + result.stderr)
        sys.exit(f"failed: {' '.join(str(c) for c in command)}")


if __name__ == "__main__":
    sys.exit(main())
