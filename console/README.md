# Tazuvi Console (C#, HTML, CSS)

A small web server a business runs on its own premises to see and manage
its Tazuvi devices: enroll them, lock a lost one, set one policy for all,
and keep an audit log. Nothing is sent to Tazuvi.

![Tazuvi Console dashboard](../docs/console.png)

## Install on a server

On Ubuntu 24.04, with the package from a
[release](https://github.com/XxPacificxX/tazuvi/releases):

```sh
sudo apt install ./tazuvi-console_0.1.0_all.deb
sudo tazuvi-console-token        # shows the admin token once
```

Open http://127.0.0.1:5080 on the server and sign in with the token. It runs
as the `tazuvi-console` service under its own locked-down user, with its
data in `/var/lib/tazuvi-console`. Only the token's hash is stored; if the
token is lost, run `sudo tazuvi-console-token` again for a new one.

It listens on the server only. To open it to your office network, edit
`/etc/default/tazuvi-console` (the address and the host names people will
type), put it behind HTTPS, and `sudo systemctl restart tazuvi-console`.

## Run from the source code

Needs the .NET 8 SDK (`sudo apt install dotnet-sdk-8.0` on Ubuntu 24.04).

```sh
dotnet run -c Release          # http://127.0.0.1:5080
```

The first start prints an admin token once. Data lives in
`~/.local/share/tazuvi/console.json` (set `TAZUVI_CONSOLE_DATA` to move it).

Secure defaults: it listens on this machine only, every API call needs the
token, and pages are served with a strict content security policy.

Tests start the real server and use its API:
`python3 -m unittest discover -s console/tests` (from the repository root,
after a Release build).

Next: an agent on each device that checks in and applies the policy, HTTPS
built in, and more than one administrator.
