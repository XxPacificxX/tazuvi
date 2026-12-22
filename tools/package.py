#!/usr/bin/env python3
"""Builds the Tazuvi install packages (.deb) for Ubuntu 24.04 and Debian.

    python3 tools/package.py                    every package this computer can build
    python3 tools/package.py ledger console     only these
    python3 tools/package.py --out DIR          where to put them (default: dist/)

Packages, for the processor this runs on (amd64 or arm64):

    tazuvi-ledger    the privacy ledger and its locked-down service (C++)
    tazuvi-desktop   the Tazuvi Desktop hardening tool and settings (Python)
    tazuvi-console   Tazuvi Console as a system service (C#, HTML, CSS)
    tazuvi-phone     the phone's privacy tool (Swift, for Mobian and other
                     Debian-based phone systems)

Install one with `sudo apt install ./tazuvi-desktop_0.1.0_all.deb`; apt
fetches what it needs from Ubuntu.
"""

import argparse
import gzip
import hashlib
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PACKAGING = ROOT / "packaging"
VERSION = (ROOT / "VERSION").read_text().strip()
MAINTAINER = "Tazuvi <112134363+XxPacificxX@users.noreply.github.com>"
HOMEPAGE = "https://xxpacificxx.github.io/tazuvi/"
# Shared libraries a binary may use, and the package that provides each.
LIBRARY_PACKAGES = {
    "libc.so.6": "libc6", "libm.so.6": "libc6", "libpthread.so.0": "libc6",
    "libdl.so.2": "libc6", "librt.so.1": "libc6", "libutil.so.1": "libc6",
    "libstdc++.so.6": "libstdc++6", "libgcc_s.so.1": "libgcc-s1", "libz.so.1": "zlib1g",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("parts", nargs="*", choices=[[], *BUILDERS], metavar="PART",
                        help=f"one of: {', '.join(BUILDERS)}")
    parser.add_argument("--out", default=str(ROOT / "dist"), help="output folder")
    args = parser.parse_args()
    check_versions()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = ROOT / "build/packages"
    built, skipped = [], []
    for name in args.parts or BUILDERS:
        builder, tool = BUILDERS[name]
        if not shutil.which(tool):
            if args.parts:
                sys.exit(f"{name}: needs {tool}, which is not installed")
            skipped.append(f"{name} (needs {tool})")
            continue
        stage = work / name
        shutil.rmtree(stage, ignore_errors=True)
        stage.mkdir(parents=True)
        print(f"== {name}", flush=True)
        built.append(builder(stage, out))
    print()
    for deb in built:
        print(f"built   {deb.relative_to(out.parent) if out.parent in deb.parents else deb}")
    for name in skipped:
        print(f"skipped {name}")
    return 0


def check_versions():
    """Every part must carry the version in the VERSION file."""
    desktop = re.search(r'__version__ = "([^"]+)"', (ROOT / "desktop/tazuvi_desktop.py").read_text())
    phone = re.search(r'tazuviVersion = "([^"]+)"',
                      (ROOT / "phone/Sources/tazuvi-phone/Version.swift").read_text())
    for name, match in [("desktop/tazuvi_desktop.py", desktop),
                        ("phone/Sources/tazuvi-phone/Version.swift", phone)]:
        if not match or match.group(1) != VERSION:
            sys.exit(f"{name} says {match and match.group(1)}, but VERSION says {VERSION}")


def architecture():
    return subprocess.run(["dpkg", "--print-architecture"], capture_output=True,
                          text=True, check=True).stdout.strip()


def run(command, **kwargs):
    print("  $ " + " ".join(str(c) for c in command), flush=True)
    subprocess.run([str(c) for c in command], check=True, **kwargs)


# ---- the packages -------------------------------------------------------------

def build_ledger(stage, out):
    build = ROOT / "build/packages/ledger-build"
    shutil.rmtree(build, ignore_errors=True)
    # libstdc++ is built in, so the package only needs the C library.
    run(["cmake", "-S", ROOT / "services/ledger", "-B", build, "-DCMAKE_BUILD_TYPE=Release",
         "-DCMAKE_EXE_LINKER_FLAGS=-static-libstdc++ -static-libgcc"], stdout=subprocess.DEVNULL)
    run(["cmake", "--build", build, "-j", str(os.cpu_count() or 2)], stdout=subprocess.DEVNULL)
    run(["ctest", "--test-dir", build, "--output-on-failure"], stdout=subprocess.DEVNULL)
    install(build / "tazuvi-ledger", stage / "usr/bin/tazuvi-ledger", 0o755, strip=True)
    install(ROOT / "services/ledger/tazuvi-ledger.service",
            stage / "usr/lib/systemd/system/tazuvi-ledger.service")
    docs(stage, "tazuvi-ledger", ROOT / "services/ledger/README.md")
    scripts(stage, PACKAGING / "ledger")
    return deb(stage, out, "tazuvi-ledger", architecture(), {
        "Depends": binary_depends(stage / "usr/bin/tazuvi-ledger"),
        "Section": "admin",
        "Description": "Tazuvi privacy ledger: which programs connect where\n"
                       " Records which program connected to which address, so you can see\n"
                       " where your data goes. The record stays on this computer, readable\n"
                       " only by root, and the service itself has no network access.",
    })


def build_desktop(stage, out):
    share = stage / "usr/share/tazuvi-desktop"
    install(ROOT / "desktop/tazuvi_desktop.py", share / "tazuvi_desktop.py")
    for source in sorted(p for p in (ROOT / "desktop/overlay").rglob("*") if p.is_file()):
        relative = source.relative_to(ROOT / "desktop/overlay")
        # The firewall rules are a script for nft, as on a running system.
        install(source, share / "overlay" / relative, 0o755 if relative.name == "nftables.conf" else 0o644)
    install(PACKAGING / "desktop/tazuvi-desktop", stage / "usr/bin/tazuvi-desktop", 0o755)
    docs(stage, "tazuvi-desktop", ROOT / "desktop/README.md")
    scripts(stage, PACKAGING / "desktop")
    return deb(stage, out, "tazuvi-desktop", "all", {
        "Depends": f"python3 (>= 3.10), nftables, unattended-upgrades, tazuvi-ledger (>= {VERSION})",
        "Recommends": "apparmor",
        # Installing Tazuvi Desktop removes crash and usage reporting, and
        # keeps it from coming back.
        "Conflicts": "apport, whoopsie, ubuntu-report, popularity-contest, kerneloops",
        "Section": "admin",
        "Description": "Tazuvi Desktop: harden this computer and check its protections\n"
                       " Turns on a firewall that blocks incoming connections, 28 kernel\n"
                       " hardening settings, Wi-Fi privacy, daily security updates and the\n"
                       " privacy ledger, and removes crash and usage reporting. Run\n"
                       " `sudo tazuvi-desktop apply`, then `tazuvi-desktop check`.",
    })


def build_console(stage, out):
    lib = stage / "usr/lib/tazuvi-console"
    env = dict(os.environ, DOTNET_CLI_TELEMETRY_OPTOUT="1", DOTNET_NOLOGO="1")
    run(["dotnet", "publish", ROOT / "console/Tazuvi.Console.csproj", "-c", "Release",
         "-o", lib, "-p:UseAppHost=false", "-p:DebugType=none", "--nologo"],
        env=env, stdout=subprocess.DEVNULL)
    for extra in [*lib.glob("*.Development.json"), lib / "web.config"]:
        extra.unlink(missing_ok=True)
    fix_modes(lib)
    install(PACKAGING / "console/tazuvi-console", stage / "usr/bin/tazuvi-console", 0o755)
    install(PACKAGING / "console/tazuvi-console-token", stage / "usr/sbin/tazuvi-console-token", 0o755)
    install(PACKAGING / "console/tazuvi-console.service",
            stage / "usr/lib/systemd/system/tazuvi-console.service")
    install(PACKAGING / "console/tazuvi-console.sysusers", stage / "usr/lib/sysusers.d/tazuvi-console.conf")
    install(PACKAGING / "console/tazuvi-console.default", stage / "etc/default/tazuvi-console")
    docs(stage, "tazuvi-console", ROOT / "console/README.md")
    scripts(stage, PACKAGING / "console")
    return deb(stage, out, "tazuvi-console", "all", {
        # Ubuntu's own .NET runtime, so it gets Ubuntu's security updates.
        "Depends": "aspnetcore-runtime-8.0, systemd",
        "Section": "admin",
        "Description": "Tazuvi Console: manage a business's Tazuvi devices\n"
                       " A web dashboard a business runs on its own server to enroll its\n"
                       " Tazuvi devices, lock a lost one, set one policy for all and keep an\n"
                       " audit log. It listens on this computer only until you change\n"
                       " /etc/default/tazuvi-console, and nothing is sent to Tazuvi.",
    })


def build_phone(stage, out):
    run(["swift", "build", "-c", "release", "--static-swift-stdlib",
         "--package-path", ROOT / "phone"], stdout=subprocess.DEVNULL)
    binary = Path(subprocess.run(
        ["swift", "build", "-c", "release", "--package-path", str(ROOT / "phone"), "--show-bin-path"],
        capture_output=True, text=True, check=True).stdout.strip()) / "tazuvi-phone"
    install(binary, stage / "usr/bin/tazuvi-phone", 0o755, strip=True)
    docs(stage, "tazuvi-phone", ROOT / "phone/README.md")
    return deb(stage, out, "tazuvi-phone", architecture(), {
        "Depends": binary_depends(stage / "usr/bin/tazuvi-phone"),
        "Recommends": "tazuvi-ledger",
        "Section": "utils",
        "Description": "Tazuvi Phone: radios, cameras, microphones and app permissions\n"
                       " Shows the phone's radio, camera and microphone switches, keeps what\n"
                       " each app may use (nothing until you allow it, and allowances can\n"
                       " run out) and summarizes the privacy ledger.",
    })


BUILDERS = {
    "ledger": (build_ledger, "cmake"),
    "desktop": (build_desktop, "dpkg-deb"),
    "console": (build_console, "dotnet"),
    "phone": (build_phone, "swift"),
}


# ---- helpers ------------------------------------------------------------------

def install(source, destination, mode=0o644, strip=False):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    if strip:
        run(["strip", "--strip-unneeded", destination])
    destination.chmod(mode)


def fix_modes(folder):
    for path in folder.rglob("*"):
        path.chmod(0o755 if path.is_dir() else 0o644)


def docs(stage, name, readme):
    folder = stage / "usr/share/doc" / name
    install(readme, folder / "README.md")
    install(ROOT / "LICENSE-MIT", folder / "LICENSE-MIT")
    install(ROOT / "LICENSE-APACHE", folder / "LICENSE-APACHE")
    (folder / "copyright").write_text(
        "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n"
        "Upstream-Name: Tazuvi\n"
        "Source: https://github.com/XxPacificxX/tazuvi\n\n"
        "Files: *\n"
        "Copyright: 2026 The Tazuvi authors\n"
        "License: MIT or Apache-2.0\n"
        f" The full texts are in /usr/share/doc/{name}/LICENSE-MIT and\n"
        " /usr/share/common-licenses/Apache-2.0.\n")
    with gzip.GzipFile(folder / "changelog.gz", "wb", mtime=0) as f:
        f.write(f"{name} ({VERSION}) noble; urgency=medium\n\n"
                f"  * Release {VERSION}.\n\n -- {MAINTAINER}  Mon, 21 Dec 2026 00:00:00 +0000\n".encode())
    fix_modes(folder)


def scripts(stage, folder):
    debian = stage / "DEBIAN"
    debian.mkdir(exist_ok=True)
    for name in ["preinst", "postinst", "prerm", "postrm"]:
        if (folder / name).exists():
            install(folder / name, debian / name, 0o755)


def binary_depends(binary):
    """The packages a compiled program needs, from its shared libraries."""
    dynamic = subprocess.run(["readelf", "-d", str(binary)], capture_output=True, text=True,
                             check=True).stdout
    needed = re.findall(r"\(NEEDED\)\s+Shared library: \[([^\]]+)\]", dynamic)
    packages = []
    for library in needed:
        if library.startswith("ld-linux"):
            continue
        if library not in LIBRARY_PACKAGES:
            sys.exit(f"{binary.name} needs {library}, which tools/package.py does not know")
        if LIBRARY_PACKAGES[library] not in packages:
            packages.append(LIBRARY_PACKAGES[library])
    symbols = subprocess.run(["objdump", "-T", str(binary)], capture_output=True, text=True,
                             check=True).stdout
    versions = {tuple(int(n) for n in v.split(".")) for v in re.findall(r"GLIBC_(\d+(?:\.\d+)+)", symbols)}
    glibc = ".".join(map(str, max(versions))) if versions else "2.17"
    return ", ".join(f"libc6 (>= {glibc})" if p == "libc6" else p for p in packages)


def deb(stage, out, name, arch, fields):
    debian = stage / "DEBIAN"
    debian.mkdir(exist_ok=True)
    files = sorted(p for p in stage.rglob("*") if p.is_file() and debian not in p.parents)
    size_kib = sum((p.stat().st_size + 1023) // 1024 for p in files)
    conffiles = [f"/{p.relative_to(stage)}" for p in files if p.relative_to(stage).parts[0] == "etc"]
    if conffiles:
        (debian / "conffiles").write_text("".join(f"{c}\n" for c in conffiles))
    (debian / "md5sums").write_text("".join(
        f"{hashlib.md5(p.read_bytes()).hexdigest()}  {p.relative_to(stage)}\n" for p in files))
    control = {"Package": name, "Version": VERSION, "Architecture": arch,
               "Maintainer": MAINTAINER, "Installed-Size": str(size_kib),
               "Priority": "optional", "Homepage": HOMEPAGE}
    control.update(fields)
    description = control.pop("Description")
    (debian / "control").write_text(
        "".join(f"{k}: {v}\n" for k, v in control.items()) + f"Description: {description}\n")
    for path in [debian, *debian.iterdir()]:
        if path.name not in {"postinst", "prerm", "postrm", "preinst"}:
            path.chmod(0o755 if path.is_dir() else 0o644)
    for folder in [stage, *(p for p in stage.rglob("*") if p.is_dir())]:
        folder.chmod(0o755)
    target = out / f"{name}_{VERSION}_{arch}.deb"
    run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", stage, target], stdout=subprocess.DEVNULL)
    return target


if __name__ == "__main__":
    sys.exit(main())
