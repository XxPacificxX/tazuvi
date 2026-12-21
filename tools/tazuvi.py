#!/usr/bin/env python3
"""Builds and tests every part of Tazuvi with one command.

    python3 tools/tazuvi.py test             build and test everything
    python3 tools/tazuvi.py test ledger      just one part
    python3 tools/tazuvi.py list             show the parts

A part whose toolchain isn't installed is skipped, unless --strict is given.
"""

import argparse
import re
import shutil
import subprocess
import sys
import time
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def check_website_links():
    """Every local link and image in website/ must point at a real file."""

    class Links(HTMLParser):
        def __init__(self):
            super().__init__()
            self.found = []

        def handle_starttag(self, tag, attrs):
            for name, value in attrs:
                if name in ("href", "src") and value:
                    self.found.append(value)

    site = ROOT / "website"
    broken = []
    pages = sorted(site.glob("*.html"))
    for page in pages:
        parser = Links()
        parser.feed(page.read_text())
        # Links built in scripts, such as ["os.html", "Tazuvi OS"].
        parser.found += re.findall(r'"([a-z-]+\.html)(?:#[\w-]*)?"', page.read_text())
        for link in parser.found:
            if re.match(r"^(https?:|mailto:|#|data:|\$\{)", link):
                continue
            target = (page.parent / link.split("#")[0].split("?")[0]).resolve()
            if not target.exists():
                broken.append(f"{page.name}: {link}")
    script = (site / "assets/site.js").read_text()
    for link in re.findall(r'"([a-z-]+\.html)(?:#[\w-]*)?"', script):
        if not (site / link).exists():
            broken.append(f"assets/site.js: {link}")
    for b in broken:
        print("  broken link:", b)
    print(f"  checked {len(pages)} pages")
    return not broken


# name: (what it is, tool it needs, commands to run)
PARTS = {
    "kernel": ("Rust microkernel, booted in QEMU (BIOS and UEFI)", "qemu-system-x86_64",
               [["make", "test"]]),
    "ledger": ("C++ privacy ledger service", "cmake",
               [["cmake", "-S", "services/ledger", "-B", "services/ledger/build"],
                ["cmake", "--build", "services/ledger/build"],
                ["ctest", "--test-dir", "services/ledger/build", "--output-on-failure"]]),
    "console": ("C# Tazuvi Console with its HTML and CSS dashboard", "dotnet",
                [["dotnet", "build", "-c", "Release", "console"],
                 [sys.executable, "-m", "unittest", "discover", "-s", "console/tests"]]),
    "desktop": ("Python hardening tool for Tazuvi Desktop (Linux)", None,
                [[sys.executable, "-m", "unittest", "discover", "-s", "desktop/tests"]]),
    "phone": ("Swift privacy core for Tazuvi Phone (Linux phones)", "swift",
              [["swift", "build", "--package-path", "phone"],
               ["swift", "test", "--package-path", "phone"]]),
    "website": ("HTML and CSS website: every local link resolves", None, [check_website_links]),
}


def run_part(name, strict):
    _, tool, steps = PARTS[name]
    if tool and not shutil.which(tool):
        print(f"== {name}: SKIP ({tool} is not installed)")
        return "fail" if strict else "skip"
    print(f"== {name}")
    started = time.time()
    for step in steps:
        ok = step() if callable(step) else subprocess.run(step, cwd=ROOT).returncode == 0
        if not ok:
            print(f"== {name}: FAIL")
            return "fail"
    print(f"== {name}: PASS ({time.time() - started:.0f} s)")
    return "pass"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("command", choices=["test", "list"])
    parser.add_argument("parts", nargs="*", help="parts to test (default: all)")
    parser.add_argument("--strict", action="store_true", help="fail when a toolchain is missing")
    args = parser.parse_args(argv)

    if args.command == "list":
        for name, (what, tool, _) in PARTS.items():
            print(f"  {name:<8} {what}" + (f" (needs {tool})" if tool else ""))
        return 0
    unknown = [p for p in args.parts if p not in PARTS]
    if unknown:
        parser.error("unknown part(s): " + ", ".join(unknown))
    results = {name: run_part(name, args.strict) for name in (args.parts or PARTS)}
    print("\nSummary:")
    for name, result in results.items():
        print(f"  {result.upper():<5} {name}")
    return 1 if "fail" in results.values() else 0


if __name__ == "__main__":
    sys.exit(main())
