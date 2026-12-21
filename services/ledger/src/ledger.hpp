// The privacy ledger: a local, append-only record of which program talked
// to which address. It never leaves the device.
#pragma once

#include <ctime>
#include <map>
#include <set>
#include <string>
#include <vector>

#include "proc_net.hpp"

namespace tazuvi {

struct Entry {
    std::string app;
    int pid = 0;
    std::string protocol;
    std::string remote;
};

// Outgoing connections to other machines, with their owners. Listening
// sockets, unconnected sockets and (unless `include_loopback`) connections
// to this machine are left out.
std::vector<Entry> outgoing(const std::vector<Connection>& connections,
                            const std::map<unsigned long, Owner>& owners,
                            bool include_loopback);

// One ledger line: {"time":"...","app":"...","pid":1,"protocol":"tcp","remote":"..."}
std::string to_json_line(const Entry& e, std::time_t when);

// Escapes a string for use inside JSON quotes.
std::string json_escape(const std::string& text);

struct AppSummary {
    unsigned long connections = 0;
    std::set<std::string> destinations;
};

// Reads ledger lines and counts connections and distinct destinations per
// app. Lines it can't read are skipped.
std::map<std::string, AppSummary> summarize(const std::vector<std::string>& lines);

}  // namespace tazuvi
