# Tazuvi Phone core (Swift on Linux)

The privacy core of Tazuvi Phone, for Linux phones such as those running
postmarketOS or Mobian with the Phosh interface (PinePhone, Librem 5 class
hardware). Written in Swift; needs Swift 6 for Linux from swift.org.

```sh
swift build && swift test
.build/debug/tazuvi-phone status           # radios, cameras, microphones
.build/debug/tazuvi-phone grant maps location 30
.build/debug/tazuvi-phone grants
.build/debug/tazuvi-phone revoke maps
.build/debug/tazuvi-phone ledger           # which apps connected where
```

- **Switches** reads Linux's radio switches (`/sys/class/rfkill`), cameras
  and microphones. A radio cut by a hardware switch shows as "cut by the
  hardware switch", which no software can undo.
- **Grants** keeps what each app may use (camera, microphone, location,
  contacts, network). Nothing is allowed until granted, grants can run out,
  and they are saved readable only by the phone's owner.
- **Ledger** reads the record written by the C++ privacy ledger service.

Next: the phone's settings app on GTK 4 and libadwaita (through Adwaita for
Swift), then enforcing grants with the system's sandbox.
