// Unit tests for the privacy ledger. No framework: each check prints its
// result and the program fails if any check fails.
#include <unistd.h>

#include <cstdio>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <sys/stat.h>

#include "ledger.hpp"
#include "proc_net.hpp"

static int failures = 0;

static void check(const std::string& name, bool ok) {
    std::cout << (ok ? "pass  " : "FAIL  ") << name << "\n";
    if (!ok) ++failures;
}

static const char* TCP_TABLE =
    "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n"
    "   0: 0100007F:0035 00000000:0000 0A 00000000:00000000 00:00000000 00000000   101        0 1111 1\n"
    "   1: 0F02000A:C350 22D8B85D:01BB 01 00000000:00000000 00:00000000 00000000  1000        0 2222 1\n"
    "   2: 0100007F:9C40 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 3333 1\n"
    "   3: garbage line\n";

static const char* TCP6_TABLE =
    "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n"
    "   0: 00000000000000000000000001000000:0016 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 4444 1\n"
    "   1: 0000000000000000FFFF00000F02000A:D431 B80D0120000000000000000001000000:01BB 01 00000000:00000000 00:00000000 00000000  1000        0 5555 1\n";

int main() {
    check("IPv4 address and port decoded", tazuvi::decode_address("0100007F:0035", false) == "127.0.0.1:53");
    check("IPv4 public address decoded", tazuvi::decode_address("22D8B85D:01BB", false) == "93.184.216.34:443");
    check("IPv6 loopback decoded", tazuvi::decode_address("00000000000000000000000001000000:0016", true) == "[::1]:22");
    check("IPv6 address decoded", tazuvi::decode_address("B80D0120000000000000000001000000:01BB", true) == "[2001:db8::1]:443");
    check("Malformed address rejected", tazuvi::decode_address("XYZ:12", false).empty() && tazuvi::decode_address("0100007F", false).empty());
    check("TCP state names", tazuvi::tcp_state("01") == "established" && tazuvi::tcp_state("0A") == "listen");

    std::istringstream tcp(TCP_TABLE);
    const auto conns = tazuvi::parse_proc_net(tcp, "tcp");
    check("Table parsed, bad line skipped", conns.size() == 3);
    check("Listening socket has no remote", !conns[0].remote_is_set && conns[0].state == "listen");
    check("Loopback connection flagged", conns[2].remote_is_loopback);

    std::istringstream tcp6(TCP6_TABLE);
    const auto conns6 = tazuvi::parse_proc_net(tcp6, "tcp6");
    check("IPv6 table parsed", conns6.size() == 2 && conns6[1].remote == "[2001:db8::1]:443");

    // A fake /proc with one process holding socket 2222.
    char dir[] = "/tmp/tazuvi-ledger-test-XXXXXX";
    check("Temporary directory created", mkdtemp(dir) != nullptr);
    const std::string root = dir;
    mkdir((root + "/4242").c_str(), 0700);
    mkdir((root + "/4242/fd").c_str(), 0700);
    std::ofstream(root + "/4242/comm") << "browser\n";
    check("Fake socket link made", symlink("socket:[2222]", (root + "/4242/fd/7").c_str()) == 0);
    check("Non-socket link made", symlink("/dev/null", (root + "/4242/fd/0").c_str()) == 0);
    const auto owners = tazuvi::socket_owners(root);
    check("Socket owner found from /proc/<pid>/fd", owners.size() == 1 && owners.at(2222).pid == 4242 && owners.at(2222).app == "browser");

    auto all = conns;
    all.insert(all.end(), conns6.begin(), conns6.end());
    const auto out = tazuvi::outgoing(all, owners, false);
    check("Only connections to other machines kept", out.size() == 2);
    check("Owner attached to its connection", out[0].app == "browser" && out[0].remote == "93.184.216.34:443");
    check("Unknown owner marked", out[1].app == "(unknown)");
    check("Loopback included on request", tazuvi::outgoing(all, owners, true).size() == 3);

    const auto line = tazuvi::to_json_line({"we\"ird\napp", 7, "tcp", "1.2.3.4:443"}, 0);
    check("Ledger line is escaped JSON", line == "{\"time\":\"1970-01-01T00:00:00Z\",\"app\":\"we\\\"ird\\napp\",\"pid\":7,\"protocol\":\"tcp\",\"remote\":\"1.2.3.4:443\"}");

    const auto apps = tazuvi::summarize({line, tazuvi::to_json_line({"we\"ird\napp", 7, "tcp", "1.2.3.4:80"}, 0),
                                         tazuvi::to_json_line({"mail", 8, "tcp", "5.6.7.8:993"}, 0), "not json"});
    check("Summary counts connections and destinations", apps.size() == 2 && apps.at("we\"ird\napp").connections == 2 &&
                                                         apps.at("we\"ird\napp").destinations.size() == 1);

    for (const char* f : {"/4242/fd/7", "/4242/fd/0", "/4242/comm"}) unlink((root + f).c_str());
    for (const char* d : {"/4242/fd", "/4242", ""}) rmdir((root + d).c_str());
    std::cout << (failures ? "ledger tests FAILED\n" : "ledger tests passed\n");
    return failures ? 1 : 0;
}
