#include "ledger.hpp"

#include <cstdio>

namespace tazuvi {

std::vector<Entry> outgoing(const std::vector<Connection>& connections,
                            const std::map<unsigned long, Owner>& owners,
                            bool include_loopback) {
    std::vector<Entry> out;
    for (const auto& c : connections) {
        if (!c.remote_is_set || c.state == "listen" || c.state == "time-wait") continue;
        if (c.remote_is_loopback && !include_loopback) continue;
        Entry e{"(unknown)", 0, c.protocol, c.remote};
        if (const auto it = owners.find(c.inode); it != owners.end()) {
            e.app = it->second.app;
            e.pid = it->second.pid;
        }
        out.push_back(e);
    }
    return out;
}

std::string json_escape(const std::string& text) {
    std::string out;
    for (const unsigned char ch : text) {
        switch (ch) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\t': out += "\\t"; break;
            default:
                if (ch < 0x20) {
                    char buf[8];
                    std::snprintf(buf, sizeof buf, "\\u%04x", ch);
                    out += buf;
                } else {
                    out += static_cast<char>(ch);
                }
        }
    }
    return out;
}

std::string to_json_line(const Entry& e, std::time_t when) {
    char stamp[32];
    std::tm utc{};
    gmtime_r(&when, &utc);
    std::strftime(stamp, sizeof stamp, "%Y-%m-%dT%H:%M:%SZ", &utc);
    return std::string("{\"time\":\"") + stamp + "\",\"app\":\"" + json_escape(e.app) +
           "\",\"pid\":" + std::to_string(e.pid) + ",\"protocol\":\"" + e.protocol +
           "\",\"remote\":\"" + json_escape(e.remote) + "\"}";
}

namespace {

// Reads the string value of `key` from one of our own ledger lines.
bool field(const std::string& line, const std::string& key, std::string& value) {
    const std::string marker = "\"" + key + "\":\"";
    auto pos = line.find(marker);
    if (pos == std::string::npos) return false;
    value.clear();
    for (pos += marker.size(); pos < line.size(); ++pos) {
        const char ch = line[pos];
        if (ch == '"') return true;
        if (ch == '\\' && pos + 1 < line.size()) {
            const char next = line[++pos];
            value += next == 'n' ? '\n' : next == 't' ? '\t' : next;
            continue;
        }
        value += ch;
    }
    return false;
}

}  // namespace

std::map<std::string, AppSummary> summarize(const std::vector<std::string>& lines) {
    std::map<std::string, AppSummary> apps;
    for (const auto& line : lines) {
        std::string app, remote;
        if (!field(line, "app", app) || !field(line, "remote", remote)) continue;
        auto& s = apps[app];
        s.connections += 1;
        s.destinations.insert(remote.substr(0, remote.rfind(':')));
    }
    return apps;
}

}  // namespace tazuvi
