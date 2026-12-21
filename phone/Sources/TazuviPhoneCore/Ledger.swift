import Foundation

/// One line of the privacy ledger that `tazuvi-ledger` (the C++ service)
/// writes: which app connected to which address, and when.
public struct LedgerEntry: Codable, Equatable, Sendable {
    public let time: String
    public let app: String
    public let pid: Int
    public let `protocol`: String
    public let remote: String
}

public struct LedgerSummary: Equatable, Sendable {
    public let app: String
    public let connections: Int
    public let destinations: Int
}

public enum Ledger {
    /// Reads a ledger file. Lines that aren't valid entries are skipped.
    public static func read(_ text: String) -> [LedgerEntry] {
        text.split(whereSeparator: \.isNewline).compactMap {
            try? JSONDecoder().decode(LedgerEntry.self, from: Data($0.utf8))
        }
    }

    /// Connections and distinct destinations per app, busiest first.
    public static func summarize(_ entries: [LedgerEntry]) -> [LedgerSummary] {
        Dictionary(grouping: entries, by: \.app).map { app, list in
            let hosts = Set(list.map { entry -> String in
                guard let colon = entry.remote.lastIndex(of: ":") else { return entry.remote }
                return String(entry.remote[..<colon])
            })
            return LedgerSummary(app: app, connections: list.count, destinations: hosts.count)
        }.sorted { ($0.connections, $1.app) > ($1.connections, $0.app) }
    }
}
