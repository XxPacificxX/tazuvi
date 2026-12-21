// Reads the kernel's table of open network sockets (/proc/net/*) and works
// out which program owns each one.
#pragma once

#include <istream>
#include <map>
#include <string>
#include <vector>

namespace tazuvi {

struct Connection {
    std::string protocol;  // "tcp", "tcp6", "udp" or "udp6"
    std::string local;     // "address:port"
    std::string remote;    // "address:port"
    std::string state;     // "established", "listen", ...
    unsigned long inode = 0;
    bool remote_is_set = false;   // false for 0.0.0.0:0 and [::]:0
    bool remote_is_loopback = false;
};

struct Owner {
    int pid = 0;
    std::string app;  // the program's name, from /proc/<pid>/comm
};

// "0100007F:0035" (IPv4) or 32 hex digits plus port (IPv6) to "127.0.0.1:53"
// or "[::1]:53". Returns an empty string for malformed input.
std::string decode_address(const std::string& hex, bool ipv6);

// Human name of a TCP state code from /proc/net/tcp ("01" -> "established").
std::string tcp_state(const std::string& code);

// Parses one /proc/net/{tcp,tcp6,udp,udp6} table.
std::vector<Connection> parse_proc_net(std::istream& in, const std::string& protocol);

// Reads all four tables under `proc_root` (normally "/proc").
std::vector<Connection> read_connections(const std::string& proc_root);

// Maps socket inode numbers to the process holding them, by reading the
// /proc/<pid>/fd links. Processes we may not inspect are skipped.
std::map<unsigned long, Owner> socket_owners(const std::string& proc_root);

}  // namespace tazuvi
