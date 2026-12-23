# Tazuvi Desktop (Linux, Python)

Tazuvi Desktop is Ubuntu 24.04 LTS, hardened. There are two ways to get it.

**On a new computer**, use the Tazuvi Desktop installer (see below). It
installs Ubuntu's desktop, the Tazuvi packages and every protection.

**On Ubuntu 24.04 you already have**, install the packages from a
[release](https://github.com/XxPacificxX/tazuvi/releases) and turn the
protections on:

```sh
sudo apt install ./tazuvi-ledger_0.1.0_amd64.deb ./tazuvi-desktop_0.1.0_all.deb
sudo tazuvi-desktop apply
tazuvi-desktop check
```

From a copy of the source code, the same tool runs as
`sudo python3 desktop/tazuvi_desktop.py apply --ledger PATH-TO-tazuvi-ledger`.

`apply --dry-run` shows every change first. What it does:

| Protection | How |
| --- | --- |
| Nothing from outside can connect in | `nftables` firewall, incoming traffic dropped by default |
| Kernel hardening | 28 settings in `overlay/etc/sysctl.d/99-tazuvi.conf`: hidden kernel addresses, no unprivileged BPF, strict debugger rules, no spoofed traffic |
| No crash or usage reporting | removes apport, whoopsie, ubuntu-report, popularity-contest and kerneloops |
| Network privacy | new Wi-Fi hardware address per connection, temporary IPv6 addresses, no connectivity pings |
| Security updates | installed automatically every day |
| SSH (if installed) | keys only, no root login |
| Privacy ledger | the C++ `tazuvi-ledger` service, sandboxed by systemd with no network access |

`check` also reports disk encryption, Secure Boot and AppArmor, which are set
when the system is installed. Each item is pass, fail or unknown, and the
command fails if anything fails.

## The installer

`installer/build_installer.py` makes the Tazuvi Desktop installer from
Ubuntu 24.04's own server installer, after checking Ubuntu's signature on it:

```sh
python3 tools/package.py ledger desktop
python3 desktop/installer/build_installer.py --debs dist
```

It adds an "Install Tazuvi Desktop" entry to the boot menu, the Tazuvi
packages and `installer/autoinstall.yaml`, and leaves out Ubuntu's offline
package store, which keeps it at about 1.9 GB, under GitHub's 2 GB limit for
release files. Each release has it ready to download. The installer asks for the
network, the disk and the first account; everything else is automatic:
Ubuntu's minimal desktop, the newest hardware support kernel, the Tazuvi
packages and `tazuvi-desktop apply`. It needs the internet to download the
desktop. On the disk screen, tick "Encrypt the LVM group with LUKS".

Write it to a USB stick with balenaEtcher or Rufus (DD mode), or
`sudo dd if=build/tazuvi-desktop-0.1.0-amd64.iso of=/dev/sdX bs=4M status=progress`.

Every change to this folder is tested on GitHub: `--test` builds an installer
that asks nothing, and `installer/test/install_test.py` installs it on a fresh
virtual computer with UEFI and Secure Boot on and the disk encrypted. At
start-up the test types a wrong passphrase, which must be refused, then the
right one, and checks that every protection passes. Then it searches the raw
disk image, as a thief with the disk would, for a random marker written
inside the encrypted part: it must not be readable.

Tests run against made-up system folders, so they never touch this computer:
`python3 -m unittest discover -s desktop/tests`.
