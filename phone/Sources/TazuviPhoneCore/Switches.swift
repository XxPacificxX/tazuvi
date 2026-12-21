import Foundation

/// The phone's privacy switches as Linux reports them.
///
/// Radios (Wi-Fi, Bluetooth, mobile data, GPS) appear in /sys/class/rfkill.
/// A *hard* block means a physical switch has cut the radio, which no
/// software can undo; a *soft* block means it was turned off in software.
/// Cameras appear in /sys/class/video4linux and microphones as capture
/// devices in /dev/snd. When a hardware kill switch cuts them, they vanish.
public struct Radio: Equatable, Sendable {
    public let name: String
    public let kind: String
    public let hardBlocked: Bool
    public let softBlocked: Bool

    public var isOff: Bool { hardBlocked || softBlocked }

    public var describe: String {
        hardBlocked ? "cut by the hardware switch" : softBlocked ? "off" : "on"
    }
}

public struct SwitchStatus: Equatable, Sendable {
    public let radios: [Radio]
    public let cameras: [String]
    public let microphones: [String]
}

public struct Switches {
    /// Folder that stands in for "/", so tests can use a made-up system.
    public let root: URL

    public init(root: URL = URL(fileURLWithPath: "/")) {
        self.root = root
    }

    public func status() -> SwitchStatus {
        SwitchStatus(radios: radios(), cameras: cameras(), microphones: microphones())
    }

    public func radios() -> [Radio] {
        let base = root.appendingPathComponent("sys/class/rfkill")
        return entries(base).compactMap { entry in
            let dir = base.appendingPathComponent(entry)
            guard let kind = read(dir, "type") else { return nil }
            return Radio(
                name: read(dir, "name") ?? entry,
                kind: Switches.friendly(kind),
                hardBlocked: read(dir, "hard") == "1",
                softBlocked: read(dir, "soft") == "1")
        }
    }

    public func cameras() -> [String] {
        let base = root.appendingPathComponent("sys/class/video4linux")
        return entries(base).map { read(base.appendingPathComponent($0), "name") ?? $0 }
    }

    /// ALSA capture devices are named pcmC<card>D<device>c.
    public func microphones() -> [String] {
        entries(root.appendingPathComponent("dev/snd"))
            .filter { $0.hasPrefix("pcmC") && $0.hasSuffix("c") }
    }

    static func friendly(_ kind: String) -> String {
        switch kind {
        case "wlan": return "Wi-Fi"
        case "bluetooth": return "Bluetooth"
        case "wwan": return "Mobile data"
        case "gps": return "GPS"
        case "nfc": return "NFC"
        default: return kind
        }
    }

    private func entries(_ dir: URL) -> [String] {
        ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).sorted()
    }

    private func read(_ dir: URL, _ file: String) -> String? {
        guard let text = try? String(contentsOf: dir.appendingPathComponent(file), encoding: .utf8) else {
            return nil
        }
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
