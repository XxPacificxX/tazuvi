Tazuvi @VERSION@ is an early preview for testing, not yet for everyday use.

## Install

**Tazuvi Desktop on a new computer:** download the installer from the
[release build](@RUN@) (`tazuvi-desktop-installer`, about 3.4 GB, sign in to
GitHub to download). Write it to a USB stick with balenaEtcher or Rufus (DD
mode) and start the computer from it. The installer asks for the network, the
disk and your account: on the disk screen, tick "Encrypt the LVM group".

**Tazuvi Desktop on Ubuntu 24.04 you already have:**

```sh
sudo apt install ./tazuvi-ledger_@VERSION@_amd64.deb ./tazuvi-desktop_@VERSION@_all.deb
sudo tazuvi-desktop apply
tazuvi-desktop check
```

**Tazuvi Console on a business's Ubuntu 24.04 server:**

```sh
sudo apt install ./tazuvi-console_@VERSION@_all.deb
sudo tazuvi-console-token
```

Then open http://127.0.0.1:5080 on that server and sign in with the token.

**Tazuvi Phone tool** on Mobian or another Debian-based phone system (arm64):
`sudo apt install ./tazuvi-phone_@VERSION@_arm64.deb`.

**Rust secure core preview:** `tazuvi-secure-core-preview-@VERSION@.iso` boots
in QEMU or on a PC (BIOS or UEFI) into the Tazuvi shell.

## Check your download

Every file's checksum is in `SHA256SUMS`, and GitHub signed a record of how
each file was built. With the GitHub CLI:

```sh
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify tazuvi-desktop_@VERSION@_all.deb --repo XxPacificxX/tazuvi
```
