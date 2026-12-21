#include "proc_net.hpp"

#include <arpa/inet.h>

#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <dirent.h>
#include <fstream>
#include <sstream>
#include <unistd.h>

namespace tazuvi {
namespace {

bool parse_hex(const std::string& text, unsigned long& out) {
    if (text.empty() || text.size() > 16) return false;
    char* end = nullptr;
    out = std::strtoul(text.c_str(), &end, 16);
    return end && *end == '\0';
}

}  // namespace

std::string decode_address(const std::string& hex, bool ipv6) {
    const auto colon = hex.find(':');
    if (colon == std::string::npos) return "";
    const std::string addr = hex.substr(0, colon);
    unsigned long port = 0;
    if (!parse_hex(hex.substr(colon + 1), port) || port > 65535) return "";

    char text[INET6_ADDRSTRLEN] = {};
    if (!ipv6) {
        unsigned long word = 0;
        if (addr.size() != 8 || !parse_hex(addr, word)) return "";
        // The kernel prints the address as a host-order (little-endian) word.
        in_addr a{};
        a.s_addr = static_cast<uint32_t>(word);
        if (!inet_ntop(AF_INET, &a, text, sizeof text)) return "";
        return std::string(text) + ":" + std::to_string(port);
    }
    if (addr.size() != 32) return "";
    in6_addr a{};
    for (int i = 0; i < 4; ++i) {
        unsigned long word = 0;
        if (!parse_hex(addr.substr(i * 8, 8), word)) return "";
        const auto w = static_cast<uint32_t>(word);
        std::memcpy(&a.s6_addr[i * 4], &w, 4);  // each word is host order
    }
    if (!inet_ntop(AF_INET6, &a, text, sizeof text)) return "";
    return "[" + std::string(text) + "]:" + std::to_string(port);
}

std::string tcp_state(const std::string& code) {
    static const std::map<std::string, std::string> names = {
        {"01", "established"}, {"02", "syn-sent"},  {"03", "syn-received"},
        {"04", "fin-wait-1"},  {"05", "fin-wait-2"}, {"06", "time-wait"},
        {"07", "closed"},      {"08", "close-wait"}, {"09", "last-ack"},
        {"0A", "listen"},      {"0B", "closing"},
    };
    const auto it = names.find(code);
    return it == names.end() ? "unknown" : it->second;
}

std::vector<Connection> parse_proc_net(std::istream& in, const std::string& protocol) {
    const bool ipv6 = protocol.back() == '6';
    const bool tcp = protocol.rfind("tcp", 0) == 0;
    std::vector<Connection> out;
    std::string line;
    std::getline(in, line);  // header
    while (std::getline(in, line)) {
        std::istringstream fields(line);
        std::string slot, local, remote, state, queues, timer, retransmits, uid, timeout;
        unsigned long inode = 0;
        if (!(fields >> slot >> local >> remote >> state >> queues >> timer >> retransmits >>
              uid >> timeout >> inode)) {
            continue;
        }
        Connection c;
        c.protocol = protocol;
        c.local = decode_address(local, ipv6);
        c.remote = decode_address(remote, ipv6);
        if (c.local.empty() || c.remote.empty()) continue;
        c.state = tcp ? tcp_state(state) : (state == "01" ? "connected" : "open");
        c.inode = inode;
        const std::string host = c.remote.substr(0, c.remote.rfind(':'));
        c.remote_is_set = host != "0.0.0.0" && host != "[::]";
        c.remote_is_loopback = host.rfind("127.", 0) == 0 || host == "[::1]" ||
                               host.rfind("[::ffff:127.", 0) == 0;
        out.push_back(c);
    }
    return out;
}

std::vector<Connection> read_connections(const std::string& proc_root) {
    std::vector<Connection> all;
    for (const char* protocol : {"tcp", "tcp6", "udp", "udp6"}) {
        std::ifstream table(proc_root + "/net/" + protocol);
        if (!table) continue;
        auto part = parse_proc_net(table, protocol);
        all.insert(all.end(), part.begin(), part.end());
    }
    return all;
}

std::map<unsigned long, Owner> socket_owners(const std::string& proc_root) {
    std::map<unsigned long, Owner> owners;
    DIR* proc = opendir(proc_root.c_str());
    if (!proc) return owners;
    while (const dirent* entry = readdir(proc)) {
        char* end = nullptr;
        const long pid = std::strtol(entry->d_name, &end, 10);
        if (pid <= 0 || *end != '\0') continue;
        const std::string base = proc_root + "/" + entry->d_name;
        std::string app;
        std::ifstream comm(base + "/comm");
        std::getline(comm, app);
        DIR* fds = opendir((base + "/fd").c_str());
        if (!fds) continue;  // not ours to inspect
        while (const dirent* fd = readdir(fds)) {
            if (fd->d_name[0] == '.') continue;
            char target[128] = {};
            const std::string link = base + "/fd/" + fd->d_name;
            const ssize_t n = readlink(link.c_str(), target, sizeof target - 1);
            if (n <= 0) continue;
            const std::string t(target, static_cast<size_t>(n));
            if (t.rfind("socket:[", 0) != 0 || t.back() != ']') continue;
            unsigned long inode = std::strtoul(t.c_str() + 8, nullptr, 10);
            owners.emplace(inode, Owner{static_cast<int>(pid), app.empty() ? "?" : app});
        }
        closedir(fds);
    }
    closedir(proc);
    return owners;
}

}  // namespace tazuvi
