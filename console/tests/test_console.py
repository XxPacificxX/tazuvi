"""End-to-end tests for Tazuvi Console: start the real server on a spare
port with an empty data file, then use its API like the dashboard does.

Run from the repository root after `dotnet build -c Release console`:
    python3 -m unittest discover -s console/tests -v
"""

import hashlib
import json
import os
import socket
import stat
import subprocess
import tempfile
import time
import unittest
import urllib.error
import urllib.request

CONSOLE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DLL = os.path.join(CONSOLE, "bin", "Release", "net8.0", "tazuvi-console.dll")


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class ConsoleTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.data = os.path.join(cls.tmp.name, "console.json")
        cls.base = f"http://127.0.0.1:{free_port()}"
        env = dict(os.environ, TAZUVI_CONSOLE_DATA=cls.data, ASPNETCORE_URLS=cls.base)
        cls.server = subprocess.Popen(
            ["dotnet", DLL], cwd=CONSOLE, env=env, stdout=subprocess.PIPE, text=True)
        cls.token = None
        for line in cls.server.stdout:
            if cls.token is None and line.startswith("  ") and len(line.strip()) == 64:
                cls.token = line.strip()
            if line.startswith("Tazuvi Console ") and "data:" in line:
                break
        for _ in range(100):
            try:
                urllib.request.urlopen(cls.base + "/")
                break
            except OSError:
                time.sleep(0.1)

    @classmethod
    def tearDownClass(cls):
        cls.server.terminate()
        cls.server.wait(timeout=10)
        cls.tmp.cleanup()

    def call(self, method, path, body=None, token=True):
        request = urllib.request.Request(self.base + path, method=method)
        if token:
            request.add_header("Authorization", "Bearer " + self.token)
        if body is not None:
            request.add_header("Content-Type", "application/json")
            request.data = json.dumps(body).encode()
        try:
            with urllib.request.urlopen(request) as r:
                text = r.read().decode()
                return r.status, (json.loads(text) if text else None), r.headers
        except urllib.error.HTTPError as e:
            text = e.read().decode()
            return e.code, (json.loads(text) if text else None), e.headers

    def test_01_token_printed_once_and_only_its_hash_stored(self):
        self.assertIsNotNone(self.token)
        with open(self.data) as f:
            saved = f.read()
        self.assertNotIn(self.token, saved)
        self.assertEqual(stat.S_IMODE(os.stat(self.data).st_mode), 0o600)

    def test_02_api_refuses_without_the_token(self):
        self.assertEqual(self.call("GET", "/api/devices", token=False)[0], 401)
        self.token, real = "0" * 64, self.token
        try:
            self.assertEqual(self.call("GET", "/api/devices")[0], 401)
        finally:
            self.token = real

    def test_03_dashboard_served_with_strict_headers(self):
        with urllib.request.urlopen(self.base + "/") as r:
            page = r.read().decode()
            self.assertIn("Tazuvi Console", page)
            self.assertIn("default-src 'self'", r.headers["Content-Security-Policy"])
            self.assertEqual(r.headers["X-Frame-Options"], "DENY")

    def test_04_enroll_lock_unlock_and_remove(self):
        status, laptop, _ = self.call("POST", "/api/devices", {
            "name": "Front desk laptop", "kind": "Laptop", "owner": "Reception", "diskEncrypted": True})
        self.assertEqual(status, 201)
        self.assertEqual(laptop["status"], "Protected")
        status, phone, _ = self.call("POST", "/api/devices", {
            "name": "Staff phone", "kind": "Phone", "owner": "Sam", "diskEncrypted": False})
        self.assertEqual(phone["status"], "NeedsUpdate")  # policy requires encryption

        status, locked, _ = self.call("POST", f"/api/devices/{phone['id']}/lock")
        self.assertEqual((status, locked["status"]), (200, "Locked"))
        _, summary, _ = self.call("GET", "/api/summary")
        self.assertEqual(summary["devices"], 2)
        self.assertEqual(summary["lockedDevices"], 1)
        self.assertEqual(summary["bytesSentToTazuvi"], 0)

        status, unlocked, _ = self.call("POST", f"/api/devices/{phone['id']}/unlock")
        self.assertEqual(unlocked["status"], "NeedsUpdate")
        self.assertEqual(self.call("DELETE", f"/api/devices/{phone['id']}")[0], 204)
        self.assertEqual(self.call("DELETE", f"/api/devices/{phone['id']}")[0], 404)

    def test_05_bad_input_is_refused(self):
        self.assertEqual(self.call("POST", "/api/devices", {"name": "", "kind": "Laptop"})[0], 400)
        self.assertEqual(self.call("POST", "/api/devices", {"name": "x" * 61, "kind": "Laptop"})[0], 400)
        self.assertEqual(self.call("POST", "/api/devices", {"name": "Toaster", "kind": "Toaster"})[0], 400)
        self.assertEqual(self.call("PUT", "/api/policy", {"lockAfterMinutes": 0})[0], 400)

    def test_06_policy_change_rechecks_devices_and_is_audited(self):
        self.call("POST", "/api/devices", {"name": "Old desktop", "kind": "Desktop", "diskEncrypted": False})
        status, policy, _ = self.call("PUT", "/api/policy", {
            "requireDiskEncryption": False, "cameraAllowed": False, "microphoneAllowed": True,
            "onlyReviewedApps": True, "lockAfterMinutes": 10})
        self.assertEqual((status, policy["cameraAllowed"]), (200, False))
        _, devices, _ = self.call("GET", "/api/devices")
        self.assertTrue(all(d["status"] == "Protected" for d in devices))
        _, audit, _ = self.call("GET", "/api/audit")
        actions = [a["action"] for a in audit]
        self.assertEqual(actions[0], "changed policy")
        self.assertIn("enrolled", actions)
        self.assertIn("locked", actions)


if __name__ == "__main__":
    unittest.main()


class Commands(unittest.TestCase):
    """The commands an admin runs on the server, outside the web dashboard."""

    def run_console(self, *args, env=None):
        return subprocess.run(["dotnet", DLL, *args], cwd=CONSOLE, env=env, capture_output=True,
                              text=True, timeout=60)

    def test_version_matches_the_version_file(self):
        with open(os.path.join(CONSOLE, "..", "VERSION")) as f:
            version = f.read().strip()
        self.assertEqual(self.run_console("--version").stdout.strip(), f"tazuvi-console {version}")

    def test_new_token_is_shown_once_and_only_its_hash_is_kept(self):
        with tempfile.TemporaryDirectory() as tmp:
            data = os.path.join(tmp, "console.json")
            env = dict(os.environ, TAZUVI_CONSOLE_DATA=data)
            first = self.run_console("--new-token", env=env).stdout.split()[-1]
            second = self.run_console("--new-token", env=env).stdout.split()[-1]
            self.assertNotEqual(first, second)
            with open(data) as f:
                saved = json.load(f)
            self.assertEqual(saved["TokenHash"], hashlib.sha256(second.encode()).hexdigest().upper())
            self.assertNotIn(second, json.dumps(saved))
            self.assertEqual(saved["Audit"][-1]["Action"], "replaced the admin token")

    def test_as_a_service_it_never_prints_the_token(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(os.environ, TAZUVI_CONSOLE_DATA=os.path.join(tmp, "console.json"),
                       ASPNETCORE_URLS=f"http://127.0.0.1:{free_port()}", TAZUVI_CONSOLE_SERVICE="1")
            server = subprocess.Popen(["dotnet", DLL], cwd=CONSOLE, env=env,
                                      stdout=subprocess.PIPE, text=True)
            lines = []
            for line in server.stdout:
                lines.append(line)
                if line.startswith("Tazuvi Console ") and "data:" in line:
                    break
            server.terminate()
            server.wait(timeout=10)
            self.assertIn("sudo tazuvi-console-token", "".join(lines))
            self.assertFalse(any(len(l.strip()) == 64 for l in lines))
