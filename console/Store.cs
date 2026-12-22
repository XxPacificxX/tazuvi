using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace Tazuvi.Console;

public enum DeviceKind { Phone, Laptop, Desktop }

public enum DeviceStatus { Protected, Locked, NeedsUpdate }

public record Device(
    string Id,
    string Name,
    DeviceKind Kind,
    string Owner,
    DeviceStatus Status,
    bool DiskEncrypted,
    DateTimeOffset Enrolled);

public record Policy(
    bool RequireDiskEncryption = true,
    bool CameraAllowed = true,
    bool MicrophoneAllowed = true,
    bool OnlyReviewedApps = true,
    int LockAfterMinutes = 5);

public record AuditEvent(DateTimeOffset Time, string Action, string Target);

/// Everything the console knows, saved as one JSON file next to it. The
/// admin token itself is never stored: only its SHA-256 hash.
public class ConsoleData
{
    public string TokenHash { get; set; } = "";
    public List<Device> Devices { get; set; } = new();
    public Policy Policy { get; set; } = new();
    public List<AuditEvent> Audit { get; set; } = new();
}

public class Store
{
    private const int MaxAudit = 1000;
    private static readonly JsonSerializerOptions Json = new()
    {
        WriteIndented = true,
        Converters = { new System.Text.Json.Serialization.JsonStringEnumConverter() },
    };

    private readonly string _path;
    private readonly object _lock = new();
    private ConsoleData _data;

    public Store(string path)
    {
        _path = path;
        _data = File.Exists(path)
            ? JsonSerializer.Deserialize<ConsoleData>(File.ReadAllText(path), Json) ?? new()
            : new();
    }

    public bool HasToken => _data.TokenHash != "";

    /// Creates the admin token on first start. Returns it so it can be shown
    /// once; returns null if a token already exists.
    public string? CreateTokenIfMissing()
    {
        lock (_lock)
        {
            return _data.TokenHash != "" ? null : NewToken();
        }
    }

    /// Replaces the admin token, for example when it was lost. The old one
    /// stops working. Returns the new token so it can be shown once.
    public string ReplaceToken()
    {
        lock (_lock)
        {
            Record("replaced the admin token", "console");
            return NewToken();
        }
    }

    private string NewToken()
    {
        var token = Convert.ToHexString(RandomNumberGenerator.GetBytes(32)).ToLowerInvariant();
        _data.TokenHash = Hash(token);
        Save();
        return token;
    }

    public bool TokenMatches(string token)
    {
        var expected = Encoding.ASCII.GetBytes(_data.TokenHash);
        var actual = Encoding.ASCII.GetBytes(Hash(token));
        return expected.Length > 0 && CryptographicOperations.FixedTimeEquals(expected, actual);
    }

    public IReadOnlyList<Device> Devices() { lock (_lock) return _data.Devices.ToList(); }

    public Policy Policy() { lock (_lock) return _data.Policy; }

    public IReadOnlyList<AuditEvent> Audit(int count)
    {
        lock (_lock) return _data.Audit.AsEnumerable().Reverse().Take(count).ToList();
    }

    public Device Enroll(string name, DeviceKind kind, string owner, bool diskEncrypted)
    {
        lock (_lock)
        {
            var status = _data.Policy.RequireDiskEncryption && !diskEncrypted
                ? DeviceStatus.NeedsUpdate
                : DeviceStatus.Protected;
            var device = new Device(
                Convert.ToHexString(RandomNumberGenerator.GetBytes(6)).ToLowerInvariant(),
                name, kind, owner, status, diskEncrypted, DateTimeOffset.UtcNow);
            _data.Devices.Add(device);
            Record("enrolled", name);
            Save();
            return device;
        }
    }

    public Device? SetLocked(string id, bool locked)
    {
        lock (_lock)
        {
            var index = _data.Devices.FindIndex(d => d.Id == id);
            if (index < 0) return null;
            var d = _data.Devices[index];
            var status = locked
                ? DeviceStatus.Locked
                : _data.Policy.RequireDiskEncryption && !d.DiskEncrypted
                    ? DeviceStatus.NeedsUpdate
                    : DeviceStatus.Protected;
            _data.Devices[index] = d with { Status = status };
            Record(locked ? "locked" : "unlocked", d.Name);
            Save();
            return _data.Devices[index];
        }
    }

    public bool Remove(string id)
    {
        lock (_lock)
        {
            var d = _data.Devices.FirstOrDefault(x => x.Id == id);
            if (d is null) return false;
            _data.Devices.Remove(d);
            Record("removed", d.Name);
            Save();
            return true;
        }
    }

    public Policy SetPolicy(Policy policy)
    {
        lock (_lock)
        {
            _data.Policy = policy;
            // Re-check every unlocked device against the new rules.
            _data.Devices = _data.Devices.Select(d => d.Status == DeviceStatus.Locked ? d : d with
            {
                Status = policy.RequireDiskEncryption && !d.DiskEncrypted
                    ? DeviceStatus.NeedsUpdate
                    : DeviceStatus.Protected,
            }).ToList();
            Record("changed policy", "all devices");
            Save();
            return policy;
        }
    }

    private void Record(string action, string target)
    {
        _data.Audit.Add(new AuditEvent(DateTimeOffset.UtcNow, action, target));
        if (_data.Audit.Count > MaxAudit) _data.Audit.RemoveRange(0, _data.Audit.Count - MaxAudit);
    }

    /// Writes to a temporary file first, readable only by this user, then
    /// swaps it in, so a crash never leaves a half-written file.
    private void Save()
    {
        var dir = Path.GetDirectoryName(Path.GetFullPath(_path))!;
        Directory.CreateDirectory(dir);
        var temp = _path + ".tmp";
        File.WriteAllText(temp, JsonSerializer.Serialize(_data, Json));
        if (!OperatingSystem.IsWindows())
            File.SetUnixFileMode(temp, UnixFileMode.UserRead | UnixFileMode.UserWrite);
        File.Move(temp, _path, overwrite: true);
    }

    private static string Hash(string token) =>
        Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(token)));
}
