# Tazuvi Console (C#, HTML, CSS)

A small web server a business runs on its own premises to see and manage
its Tazuvi devices: enroll them, lock a lost one, set one policy for all,
and keep an audit log. Nothing is sent to Tazuvi.

![Tazuvi Console dashboard](../docs/console.png)

Needs the .NET 8 SDK (`sudo apt install dotnet-sdk-8.0` on Ubuntu 24.04).

```sh
dotnet run -c Release          # http://127.0.0.1:5080
```

The first start prints an admin token once; sign in with it. Only its hash
is stored. Data lives in `~/.local/share/tazuvi/console.json` (set
`TAZUVI_CONSOLE_DATA` to move it), readable only by the server's user.

Secure defaults: it listens on this machine only, every API call needs the
token, and pages are served with a strict content security policy. To open
it to your office network, set `ASPNETCORE_URLS=http://0.0.0.0:5080` and
`AllowedHosts=console.example.lan`, and put it behind HTTPS.

Tests start the real server and use its API:
`python3 -m unittest discover -s console/tests` (from the repository root,
after a Release build).

Next: an agent on each device that checks in and applies the policy, HTTPS
built in, and more than one administrator.
