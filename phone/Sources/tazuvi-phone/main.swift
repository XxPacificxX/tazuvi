// tazuvi-phone: the phone's privacy status from the command line.
//
//   tazuvi-phone status                       switches, cameras and microphones
//   tazuvi-phone ledger [FILE]                which apps connected where
//   tazuvi-phone grants                       what each app may use
//   tazuvi-phone grant APP PERMISSION [MINUTES]
//   tazuvi-phone revoke APP [PERMISSION]
//   tazuvi-phone --version
import Foundation
import TazuviPhoneCore

let home = FileManager.default.homeDirectoryForCurrentUser
let dataDir = ProcessInfo.processInfo.environment["XDG_DATA_HOME"].map { URL(fileURLWithPath: $0) }
    ?? home.appendingPathComponent(".local/share")
let grantsFile = dataDir.appendingPathComponent("tazuvi/grants.json")

func usage() -> Never {
    print("""
    usage: tazuvi-phone status
           tazuvi-phone ledger [FILE]
           tazuvi-phone grants
           tazuvi-phone grant APP PERMISSION [MINUTES]
           tazuvi-phone revoke APP [PERMISSION]
    permissions: \(Permission.allCases.map(\.rawValue).joined(separator: ", "))
    """)
    exit(2)
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("tazuvi-phone: \(message)\n".utf8))
    exit(1)
}

var args = Array(CommandLine.arguments.dropFirst())
guard let command = args.first else { usage() }
args.removeFirst()
if command == "--version" {
    print("tazuvi-phone \(tazuviVersion)")
    exit(0)
}

switch command {
case "status":
    let s = Switches().status()
    print("Radios:")
    if s.radios.isEmpty { print("  none found") }
    for r in s.radios { print("  \(r.kind.padding(toLength: 12, withPad: " ", startingAt: 0)) \(r.describe)") }
    print("Cameras: \(s.cameras.isEmpty ? "none connected (or cut by the switch)" : s.cameras.joined(separator: ", "))")
    print("Microphones: \(s.microphones.isEmpty ? "none connected (or cut by the switch)" : "\(s.microphones.count) connected")")

case "ledger":
    let file = args.first ?? dataDir.appendingPathComponent("tazuvi/ledger.jsonl").path
    guard let text = try? String(contentsOfFile: file, encoding: .utf8) else { fail("no ledger at \(file) yet") }
    let summary = Ledger.summarize(Ledger.read(text))
    print("APP               CONNECTIONS  DESTINATIONS")
    for s in summary {
        print("\(s.app.padding(toLength: 18, withPad: " ", startingAt: 0))\(String(s.connections).padding(toLength: 13, withPad: " ", startingAt: 0))\(s.destinations)")
    }

case "grants":
    let grants = try Grants(file: grantsFile)
    try grants.expire()
    if grants.all.isEmpty { print("No app has been granted anything.") }
    for g in grants.all.sorted(by: { ($0.app, $0.permission.rawValue) < ($1.app, $1.permission.rawValue) }) {
        let until = g.until.map { "until \(ISO8601DateFormatter().string(from: $0))" } ?? "until taken back"
        print("  \(g.app): \(g.permission.rawValue), \(until)")
    }

case "grant":
    guard args.count >= 2, let permission = Permission(rawValue: args[1]) else { usage() }
    let until = args.count > 2 ? Double(args[2]).map { Date().addingTimeInterval($0 * 60) } : nil
    try Grants(file: grantsFile).grant(args[0], permission, until: until)
    print("\(args[0]) may now use the \(permission.rawValue)\(until == nil ? "" : " for \(args[2]) minutes").")

case "revoke":
    guard let app = args.first else { usage() }
    let permission = args.count > 1 ? Permission(rawValue: args[1]) : nil
    if args.count > 1 && permission == nil { usage() }
    let removed = try Grants(file: grantsFile).revoke(app, permission)
    print("Took back \(removed) permission(s) from \(app).")

default:
    usage()
}
