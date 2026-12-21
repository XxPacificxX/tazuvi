// Tazuvi Console: a small web server a business runs on its own premises
// to see and manage its Tazuvi devices. Nothing is ever sent to Tazuvi.
//
//   dotnet run                         listens on http://127.0.0.1:5080
//   TAZUVI_CONSOLE_DATA=path           where to keep its data file
//   ASPNETCORE_URLS=http://...:port    listen somewhere else (then also set
//   AllowedHosts=name;name to the host names people will type)
using Tazuvi.Console;

var builder = WebApplication.CreateBuilder(args);
if (Environment.GetEnvironmentVariable("ASPNETCORE_URLS") is null)
    builder.WebHost.UseUrls("http://127.0.0.1:5080"); // this machine only, by default
builder.Services.ConfigureHttpJsonOptions(o =>
    o.SerializerOptions.Converters.Add(new System.Text.Json.Serialization.JsonStringEnumConverter()));

var dataPath = Environment.GetEnvironmentVariable("TAZUVI_CONSOLE_DATA")
    ?? Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "tazuvi", "console.json");
var store = new Store(dataPath);
builder.Services.AddSingleton(store);

var app = builder.Build();

if (store.CreateTokenIfMissing() is { } token)
{
    Console.WriteLine("Tazuvi Console admin token (shown once, keep it safe):");
    Console.WriteLine($"  {token}");
}
Console.WriteLine($"Tazuvi Console data: {dataPath}");

// Strict browser rules: only this server's own files, no framing, no referrer.
app.Use(async (context, next) =>
{
    var h = context.Response.Headers;
    h.ContentSecurityPolicy = "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";
    h.XContentTypeOptions = "nosniff";
    h.XFrameOptions = "DENY";
    h["Referrer-Policy"] = "no-referrer";
    h["Cache-Control"] = "no-store";
    await next();
});

// Every API call needs the admin token: the device list is private too.
app.Use(async (context, next) =>
{
    if (context.Request.Path.StartsWithSegments("/api"))
    {
        var header = context.Request.Headers.Authorization.ToString();
        var given = header.StartsWith("Bearer ", StringComparison.Ordinal) ? header[7..] : "";
        if (!store.TokenMatches(given))
        {
            context.Response.StatusCode = StatusCodes.Status401Unauthorized;
            await context.Response.WriteAsJsonAsync(new { error = "the admin token is missing or wrong" });
            return;
        }
    }
    await next();
});

app.UseDefaultFiles();
app.UseStaticFiles();

var api = app.MapGroup("/api");

api.MapGet("/summary", (Store s) =>
{
    var devices = s.Devices();
    return new
    {
        devices = devices.Count,
        protectedDevices = devices.Count(d => d.Status == DeviceStatus.Protected),
        lockedDevices = devices.Count(d => d.Status == DeviceStatus.Locked),
        needUpdate = devices.Count(d => d.Status == DeviceStatus.NeedsUpdate),
        bytesSentToTazuvi = 0,
    };
});

api.MapGet("/devices", (Store s) => s.Devices());

api.MapPost("/devices", (EnrollRequest r, Store s) =>
{
    var name = r.Name?.Trim() ?? "";
    var owner = r.Owner?.Trim() ?? "";
    if (name.Length is 0 or > 60 || owner.Length > 60)
        return Results.BadRequest(new { error = "name must be 1 to 60 characters, owner at most 60" });
    if (r.Kind is not { } kind || !Enum.IsDefined(kind))
        return Results.BadRequest(new { error = "kind must be Phone, Laptop or Desktop" });
    var device = s.Enroll(name, kind, owner, r.DiskEncrypted);
    return Results.Created($"/api/devices/{device.Id}", device);
});

api.MapPost("/devices/{id}/lock", (string id, Store s) =>
    s.SetLocked(id, true) is { } d ? Results.Ok(d) : Results.NotFound());

api.MapPost("/devices/{id}/unlock", (string id, Store s) =>
    s.SetLocked(id, false) is { } d ? Results.Ok(d) : Results.NotFound());

api.MapDelete("/devices/{id}", (string id, Store s) =>
    s.Remove(id) ? Results.NoContent() : Results.NotFound());

api.MapGet("/policy", (Store s) => s.Policy());

api.MapPut("/policy", (Policy p, Store s) =>
    p.LockAfterMinutes is < 1 or > 240
        ? Results.BadRequest(new { error = "lock time must be 1 to 240 minutes" })
        : Results.Ok(s.SetPolicy(p)));

api.MapGet("/audit", (Store s) => s.Audit(100));

app.Run();

record EnrollRequest(string? Name, DeviceKind? Kind, string? Owner, bool DiskEncrypted);
