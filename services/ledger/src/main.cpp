// tazuvi-ledger: shows and records which programs connect to which
// addresses. Everything stays on this device.
//
//   tazuvi-ledger now [--all]                 connections open right now
//   tazuvi-ledger watch [--interval S] [--log FILE] [--count N]
//                                             record new connections as they appear
//   tazuvi-ledger summary [--log FILE]        connections per app, from the record

#include <unistd.h>

#include <cstdlib>
#include <ctime>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <set>
#include <string>
#include <sys/stat.h>
#include <vector>

#include "ledger.hpp"
#include "proc_net.hpp"

namespace {

struct Options {
    std::string command;
    std::string proc_root = "/proc";
    std::string log;
    unsigned interval = 2;
    long count = -1;  // polls before stopping; -1 = forever
    bool all = false;
};

std::string default_log() {
    const char* data = std::getenv("XDG_DATA_HOME");
    const char* home = std::getenv("HOME");
    std::string dir = data && *data ? data : std::string(home ? home : ".") + "/.local/share";
    return dir + "/tazuvi/ledger.jsonl";
}

void make_parent_dirs(const std::string& path) {
    for (size_t pos = 1; (pos = path.find('/', pos)) != std::string::npos; ++pos) {
        mkdir(path.substr(0, pos).c_str(), 0700);  // private to this user
    }
}

int usage() {
    std::cerr << "usage: tazuvi-ledger now [--all]\n"
                 "       tazuvi-ledger watch [--interval SECONDS] [--log FILE] [--count N]\n"
                 "       tazuvi-ledger summary [--log FILE]\n";
    return 2;
}

int now(const Options& o) {
    const auto entries = tazuvi::outgoing(tazuvi::read_connections(o.proc_root),
                                          tazuvi::socket_owners(o.proc_root), o.all);
    std::cout << std::left << std::setw(18) << "APP" << std::setw(8) << "PID" << std::setw(7)
              << "PROTO" << "REMOTE\n";
    for (const auto& e : entries) {
        std::cout << std::setw(18) << e.app << std::setw(8) << e.pid << std::setw(7)
                  << e.protocol << e.remote << "\n";
    }
    if (entries.empty()) std::cout << "(no connections to other machines right now)\n";
    return 0;
}

int watch(const Options& o) {
    const std::string path = o.log.empty() ? default_log() : o.log;
    make_parent_dirs(path);
    std::ofstream log(path, std::ios::app);
    if (!log) {
        std::cerr << "tazuvi-ledger: cannot write " << path << "\n";
        return 1;
    }
    chmod(path.c_str(), 0600);
    std::cerr << "Recording new connections to " << path << "\n";
    std::set<std::string> previous;
    for (long poll = 0; o.count < 0 || poll < o.count; ++poll) {
        std::set<std::string> current;
        const auto entries = tazuvi::outgoing(tazuvi::read_connections(o.proc_root),
                                              tazuvi::socket_owners(o.proc_root), o.all);
        for (const auto& e : entries) {
            const std::string key = e.app + " " + e.protocol + " " + e.remote;
            // Log each app-and-destination pair once while it stays open.
            if (!current.insert(key).second || previous.count(key)) continue;
            const std::string line = tazuvi::to_json_line(e, std::time(nullptr));
            log << line << "\n" << std::flush;
            std::cout << line << "\n" << std::flush;
        }
        previous.swap(current);
        if (o.count < 0 || poll + 1 < o.count) sleep(o.interval);
    }
    return 0;
}

int summary(const Options& o) {
    const std::string path = o.log.empty() ? default_log() : o.log;
    std::ifstream log(path);
    if (!log) {
        std::cerr << "tazuvi-ledger: no record at " << path << " yet\n";
        return 1;
    }
    std::vector<std::string> lines;
    for (std::string line; std::getline(log, line);) lines.push_back(line);
    const auto apps = tazuvi::summarize(lines);
    std::cout << std::left << std::setw(18) << "APP" << std::setw(14) << "CONNECTIONS"
              << "DESTINATIONS\n";
    for (const auto& [app, s] : apps) {
        std::cout << std::setw(18) << app << std::setw(14) << s.connections
                  << s.destinations.size() << "\n";
    }
    return 0;
}

}  // namespace

int main(int argc, char** argv) {
    Options o;
    std::vector<std::string> args(argv + 1, argv + argc);
    if (args.empty()) return usage();
    if (args[0] == "--version") {
        std::cout << "tazuvi-ledger " << TAZUVI_VERSION << "\n";
        return 0;
    }
    o.command = args[0];
    for (size_t i = 1; i < args.size(); ++i) {
        const auto& a = args[i];
        const bool has_value = i + 1 < args.size();
        if (a == "--all") o.all = true;
        else if (a == "--log" && has_value) o.log = args[++i];
        else if (a == "--proc" && has_value) o.proc_root = args[++i];
        else if (a == "--interval" && has_value) o.interval = std::stoul(args[++i]);
        else if (a == "--count" && has_value) o.count = std::stol(args[++i]);
        else return usage();
    }
    if (o.command == "now") return now(o);
    if (o.command == "watch") return watch(o);
    if (o.command == "summary") return summary(o);
    return usage();
}
