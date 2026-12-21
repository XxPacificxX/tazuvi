import Foundation

/// What an app may use. Nothing is allowed unless the person grants it.
public enum Permission: String, Codable, CaseIterable, Sendable {
    case camera, microphone, location, contacts, network
}

/// A grant can be for good, for one session, or until a set time.
public struct Grant: Codable, Equatable, Sendable {
    public let app: String
    public let permission: Permission
    public let until: Date?  // nil = until taken back

    public init(app: String, permission: Permission, until: Date? = nil) {
        self.app = app
        self.permission = permission
        self.until = until
    }
}

/// The phone's list of grants, saved as JSON readable only by its owner.
public final class Grants {
    public private(set) var all: [Grant]
    private let file: URL?

    public init(file: URL?) throws {
        self.file = file
        if let file, FileManager.default.fileExists(atPath: file.path) {
            all = try JSONDecoder.tazuvi.decode([Grant].self, from: Data(contentsOf: file))
        } else {
            all = []
        }
    }

    /// True if `app` may use `permission` at time `now`.
    public func allows(_ app: String, _ permission: Permission, now: Date = Date()) -> Bool {
        all.contains { $0.app == app && $0.permission == permission && ($0.until.map { now < $0 } ?? true) }
    }

    public func grant(_ app: String, _ permission: Permission, until: Date? = nil) throws {
        all.removeAll { $0.app == app && $0.permission == permission }
        all.append(Grant(app: app, permission: permission, until: until))
        try save()
    }

    /// Takes back one permission, or every permission when `permission` is nil.
    @discardableResult
    public func revoke(_ app: String, _ permission: Permission? = nil) throws -> Int {
        let before = all.count
        all.removeAll { $0.app == app && (permission == nil || $0.permission == permission) }
        try save()
        return before - all.count
    }

    /// Drops grants whose time has run out.
    public func expire(now: Date = Date()) throws {
        all.removeAll { $0.until.map { now >= $0 } ?? false }
        try save()
    }

    private func save() throws {
        guard let file else { return }
        try FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700])
        try JSONEncoder.tazuvi.encode(all).write(to: file, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}

extension JSONEncoder {
    static var tazuvi: JSONEncoder {
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        return e
    }
}

extension JSONDecoder {
    static var tazuvi: JSONDecoder {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }
}
