# Tazuvi Desktop (Linux, Python)

Tazuvi Desktop is Ubuntu 24.04 LTS, hardened. `tazuvi_desktop.py` applies
the hardening and checks how well a computer is protected.

```sh
sudo python3 tazuvi_desktop.py apply --ledger ../services/ledger/build/tazuvi-ledger
python3 tazuvi_desktop.py check
```

`apply --dry-run` shows every change first. What it does:

| Protection | How |
| --- | --- |
| Nothing from outside can connect in | `nftables` firewall, incoming traffic dropped by default |
| Kernel hardening | 28 settings in `overlay/etc/sysctl.d/90-tazuvi.conf`: hidden kernel addresses, no unprivileged BPF, strict debugger rules, no spoofed traffic |
| No crash or usage reporting | removes apport, whoopsie, ubuntu-report, popularity-contest and kerneloops |
| Network privacy | new Wi-Fi hardware address per connection, temporary IPv6 addresses, no connectivity pings |
| Security updates | installed automatically every day |
| SSH (if installed) | keys only, no root login |
| Privacy ledger | the C++ `tazuvi-ledger` service, sandboxed by systemd with no network access |

`check` also reports disk encryption, Secure Boot and AppArmor, which are set
when the system is installed. Each item is pass, fail or unknown, and the
command fails if anything fails.

`autoinstall/autoinstall.yaml` is a draft installer configuration for Ubuntu
24.04 that applies all of this during installation. It has not been tried on
a real install yet.

Tests run against made-up system folders, so they never touch this computer:
`python3 -m unittest discover -s desktop/tests`.
