// The in-game HUD's link to the VIceBench app: three small text files in the
// vicebench-hud folder beside the plugin.
//
//   state.txt    app -> HUD   what's being recorded, the camera route's legs,
//                             the hotkeys. Rewritten at least once a second,
//                             which is how the HUD knows the app is open.
//   catalog.txt  app -> HUD   vehicles, weapons and places.
//   request.txt  HUD -> app   one request; the app deletes it when it has it.
//
// All three are lines of text. The app does the recording and keeps the
// scenes (src-tauri/src/hud_bridge.rs); the HUD only asks and shows.
#pragma once

#include "main.h"

#include <cstdio>
#include <cstdlib>
#include <deque>
#include <map>
#include <string>
#include <vector>

namespace hudlink {

struct Vehicle {
    uint64_t key;
    std::string name, group;
};
struct Weapon {
    uint32_t hash;
    std::string name, group;
};
struct Place {
    std::string id, name, group, kind;
    float x, y;
    bool confirmed;
};

enum class Pending { None, Route, Orbit, Walk, Drive };

struct State {
    bool alive = false;    // the app is open
    bool hidden = false;   // a benchmark is running: draw nothing
    bool recording = false;
    bool playing = false;  // a preview or a replay
    Pending pending = Pending::None;
    std::vector<int> legs;  // milliseconds between stops
    int stops = 0;
    int planned = 0;          // how many routes planned here were saved
    std::string plannedName;  // and what the last one is called
    int menuKey = VK_OEM_5;
    std::string menuLabel = "\\", record = "/", add = ".", undo = "End", longer = "PgUp", shorter = "PgDn";
    ULONGLONG recordingSince = 0, playingSince = 0;
};

inline State g_state;
inline std::vector<Vehicle> g_vehicles;
inline std::vector<Weapon> g_weapons;
inline std::vector<Place> g_places;
inline std::string g_folder;  // for fopen, with a slash at the end
inline bool g_unanswered = false;  // a request nobody picked up

using Fields = std::map<std::string, std::string>;

inline bool readAll(const std::string& path, std::string& out) {
    FILE* f = fopen(path.c_str(), "rb");
    if (!f) return false;
    out.clear();
    char buffer[4096];
    for (size_t n; (n = fread(buffer, 1, sizeof buffer, f)) > 0;) out.append(buffer, n);
    fclose(f);
    return true;
}

inline std::vector<std::string> split(const std::string& line, char by) {
    std::vector<std::string> out;
    size_t from = 0;
    for (size_t at; (at = line.find(by, from)) != std::string::npos; from = at + 1) out.push_back(line.substr(from, at - from));
    out.push_back(line.substr(from));
    return out;
}

inline Fields fields(const std::string& text) {
    Fields out;
    for (const std::string& line : split(text, '\n')) {
        const size_t eq = line.find('=');
        if (eq != std::string::npos) out[line.substr(0, eq)] = line.substr(eq + 1);
    }
    return out;
}

inline void loadCatalog() {
    std::string text;
    if (!readAll(g_folder + "catalog.txt", text)) return;
    g_vehicles.clear();
    g_weapons.clear();
    g_places.clear();
    for (const std::string& line : split(text, '\n')) {
        const std::vector<std::string> p = split(line, '|');
        if (p[0] == "v" && p.size() >= 4) g_vehicles.push_back({strtoull(p[1].c_str(), nullptr, 16), p[2], p[3]});
        else if (p[0] == "w" && p.size() >= 4) g_weapons.push_back({static_cast<uint32_t>(strtoul(p[1].c_str(), nullptr, 16)), p[2], p[3]});
        else if (p[0] == "p" && p.size() >= 8)
            g_places.push_back({p[1], p[2], p[3], p[4], static_cast<float>(atof(p[5].c_str())), static_cast<float>(atof(p[6].c_str())), p[7] == "1"});
    }
}

inline void apply(const Fields& f) {
    const auto text = [&f](const char* key, std::string& out) {
        const auto it = f.find(key);
        if (it != f.end()) out = it->second;
    };
    const auto number = [&f](const char* key, int fallback) {
        const auto it = f.find(key);
        return it != f.end() ? atoi(it->second.c_str()) : fallback;
    };
    State& s = g_state;
    const ULONGLONG now = GetTickCount64();
    s.hidden = number("hidden", 0) != 0;
    const bool recording = number("recording", 0) != 0;
    if (recording && !s.recording) s.recordingSince = now - static_cast<ULONGLONG>(std::max(0, number("recording_ms", 0)));
    s.recording = recording;
    const bool playing = number("playing", 0) != 0;
    if (playing && !s.playing) s.playingSince = now;
    s.playing = playing;
    std::string pending;
    text("pending", pending);
    s.pending = pending == "route"   ? Pending::Route
                : pending == "orbit" ? Pending::Orbit
                : pending == "walk"  ? Pending::Walk
                : pending == "drive" ? Pending::Drive
                                     : Pending::None;
    s.stops = number("stops", 0);
    std::string legs;
    text("legs", legs);
    s.legs.clear();
    if (!legs.empty())
        for (const std::string& leg : split(legs, ',')) s.legs.push_back(atoi(leg.c_str()));
    std::string planned;
    text("planned", planned);
    if (const size_t bar = planned.find('|'); bar != std::string::npos) s.planned = atoi(planned.c_str()), s.plannedName = planned.substr(bar + 1);
    s.menuKey = number("menu_key", s.menuKey);
    text("menu_label", s.menuLabel);
    text("record", s.record);
    text("add", s.add);
    text("undo", s.undo);
    text("longer", s.longer);
    text("shorter", s.shorter);
}

struct Request {
    std::string text;
    ULONGLONG wroteAt = 0;
};
inline std::deque<Request> g_requests;

inline void ask(const std::string& action, const std::string& more = std::string()) { g_requests.push_back({"action=" + action + "\n" + more}); }

// A few times a second.
inline void tick() {
    static ULONGLONG next = 0, changedAt = 0;
    static std::string last, catalog;
    const ULONGLONG now = GetTickCount64();
    if (now < next) return;
    next = now + (g_state.hidden ? 1000 : 150);

    std::string text;
    if (readAll(g_folder + "state.txt", text)) {
        if (text != last) {
            // The first one may be left over from yesterday: its keys and its
            // catalog are good, but only a change means the app is open.
            const bool leftover = last.empty();
            last = text;
            const Fields f = fields(text);
            apply(f);
            if (!leftover) changedAt = now;
            const auto it = f.find("catalog");
            if (it != f.end() && it->second != catalog) {
                catalog = it->second;
                loadCatalog();
            }
        }
        // Nothing is written while a benchmark runs, so silence means nothing
        // then. After half an hour it does: the app is gone.
        const ULONGLONG quiet = g_state.hidden ? 1800000 : 4000;
        g_state.alive = changedAt != 0 && now - changedAt < quiet;
        if (!g_state.alive) {
            g_state.hidden = g_state.recording = g_state.playing = false;
            g_state.pending = Pending::None;
        }
    }

    if (g_requests.empty()) return;
    const std::string path = g_folder + "request.txt";
    Request& r = g_requests.front();
    if (r.wroteAt == 0) {
        const std::string tmp = path + ".tmp";
        FILE* f = fopen(tmp.c_str(), "wb");
        if (!f) {
            g_requests.clear();
            g_unanswered = true;
            return;
        }
        fwrite(r.text.data(), 1, r.text.size(), f);
        fclose(f);
        MoveFileExA(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING);
        r.wroteAt = now;
        return;
    }
    std::string left;
    if (!readAll(path, left)) {  // taken
        g_requests.pop_front();
    } else if (now - r.wroteAt > 6000) {
        remove(path.c_str());
        g_requests.clear();
        g_unanswered = true;
    }
}

}  // namespace hudlink
