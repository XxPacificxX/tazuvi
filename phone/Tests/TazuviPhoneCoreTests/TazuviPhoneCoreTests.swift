import Foundation
import XCTest

@testable import TazuviPhoneCore

final class SwitchesTests: XCTestCase {
    var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("tazuvi-phone-\(UUID())")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: root)
    }

    func write(_ path: String, _ text: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    func radio(_ n: Int, _ type: String, hard: Int, soft: Int) throws {
        try write("sys/class/rfkill/rfkill\(n)/type", "\(type)\n")
        try write("sys/class/rfkill/rfkill\(n)/name", "phy\(n)\n")
        try write("sys/class/rfkill/rfkill\(n)/hard", "\(hard)\n")
        try write("sys/class/rfkill/rfkill\(n)/soft", "\(soft)\n")
    }

    func testRadiosReportHardwareAndSoftwareSwitches() throws {
        try radio(0, "wlan", hard: 0, soft: 0)
        try radio(1, "bluetooth", hard: 0, soft: 1)
        try radio(2, "wwan", hard: 1, soft: 0)
        let radios = Switches(root: root).radios()
        XCTAssertEqual(radios.map(\.kind), ["Wi-Fi", "Bluetooth", "Mobile data"])
        XCTAssertEqual(radios.map(\.describe), ["on", "off", "cut by the hardware switch"])
        XCTAssertEqual(radios.map(\.isOff), [false, true, true])
    }

    func testCamerasAndMicrophonesAreFound() throws {
        try write("sys/class/video4linux/video0/name", "Front camera\n")
        try write("dev/snd/pcmC0D0c", "")
        try write("dev/snd/pcmC0D0p", "")  // playback, not a microphone
        let status = Switches(root: root).status()
        XCTAssertEqual(status.cameras, ["Front camera"])
        XCTAssertEqual(status.microphones, ["pcmC0D0c"])
    }

    func testCutDevicesSimplyDisappear() {
        let status = Switches(root: root).status()
        XCTAssertEqual(status, SwitchStatus(radios: [], cameras: [], microphones: []))
    }
}

final class GrantsTests: XCTestCase {
    func testNothingIsAllowedUntilGranted() throws {
        let grants = try Grants(file: nil)
        XCTAssertFalse(grants.allows("maps", .location))
        try grants.grant("maps", .location)
        XCTAssertTrue(grants.allows("maps", .location))
        XCTAssertFalse(grants.allows("maps", .camera))
        XCTAssertFalse(grants.allows("game", .location))
    }

    func testTimedGrantsRunOut() throws {
        let grants = try Grants(file: nil)
        let now = Date()
        try grants.grant("video-call", .camera, until: now.addingTimeInterval(60))
        XCTAssertTrue(grants.allows("video-call", .camera, now: now))
        XCTAssertFalse(grants.allows("video-call", .camera, now: now.addingTimeInterval(61)))
        try grants.expire(now: now.addingTimeInterval(61))
        XCTAssertTrue(grants.all.isEmpty)
    }

    func testRevokeOneOrAll() throws {
        let grants = try Grants(file: nil)
        try grants.grant("chat", .camera)
        try grants.grant("chat", .microphone)
        try grants.grant("chat", .contacts)
        XCTAssertEqual(try grants.revoke("chat", .camera), 1)
        XCTAssertTrue(grants.allows("chat", .microphone))
        XCTAssertEqual(try grants.revoke("chat"), 2)
        XCTAssertFalse(grants.allows("chat", .microphone))
    }

    func testGrantsAreSavedPrivately() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("tazuvi-grants-\(UUID())/grants.json")
        defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        try Grants(file: file).grant("maps", .location)
        XCTAssertTrue(try Grants(file: file).allows("maps", .location))
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)
    }
}

final class LedgerTests: XCTestCase {
    func testLedgerLinesFromTheCppServiceAreSummarized() {
        let text = """
        {"time":"2026-12-21T22:50:00Z","app":"browser","pid":10,"protocol":"tcp","remote":"93.184.216.34:443"}
        {"time":"2026-12-21T22:50:02Z","app":"browser","pid":10,"protocol":"tcp","remote":"93.184.216.34:80"}
        {"time":"2026-12-21T22:50:03Z","app":"browser","pid":10,"protocol":"tcp6","remote":"[2001:db8::1]:443"}
        {"time":"2026-12-21T22:50:04Z","app":"mail","pid":11,"protocol":"tcp","remote":"5.6.7.8:993"}
        not json
        """
        let entries = Ledger.read(text)
        XCTAssertEqual(entries.count, 4)
        XCTAssertEqual(Ledger.summarize(entries), [
            LedgerSummary(app: "browser", connections: 3, destinations: 2),
            LedgerSummary(app: "mail", connections: 1, destinations: 1),
        ])
    }
}
