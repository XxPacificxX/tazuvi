# Privacy ledger (C++)

`tazuvi-ledger` records which program connected to which address, so you
can see where your data goes. The record stays on the device, readable only
by its owner, and the service itself has no network access.

```sh
cmake -S . -B build && cmake --build build && ctest --test-dir build
./build/tazuvi-ledger now                  # connections open right now
./build/tazuvi-ledger watch                # record new ones as they appear
./build/tazuvi-ledger summary              # connections per app
```

It reads the kernel's socket tables in `/proc/net` and matches each socket
to its program through `/proc/<pid>/fd`. Run as a normal user it sees your
own programs; Tazuvi Desktop runs it as a locked-down system service
(`desktop/overlay/etc/systemd/system/tazuvi-ledger.service`) so it sees all
of them. Records are JSON lines in `~/.local/share/tazuvi/ledger.jsonl` (or
`/var/lib/tazuvi/ledger.jsonl` for the service), which Tazuvi Phone's
`tazuvi-phone ledger` also reads.
