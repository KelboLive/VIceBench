// VIceBench's in-game menu and route timeline, so building a scene never
// needs a trip out of the game.
//
// Three tabs: Create (a route planned on the map, in hud_plan.h, or one made by
// hand: walkthroughs, drives, camera routes, orbits), Travel
// (go to a mapped place, plan a route too, be driven there, mark where a camera
// route starts) and Setup
// (vehicle, weapon, weather, wanted level, god mode). While a camera route is
// being built its timeline stays on screen with the menu closed.
//
// Recording and saving belong to the app (hud_link.h carries the requests);
// everything that only touches the world runs right here. While a benchmark
// runs the HUD draws nothing and answers to nothing, so it can't cost frames
// or end up in the picture.
//
// tick() draws and never waits. Anything that waits (a teleport, a spawn, a
// weapon) goes through `jobs`, which the command fiber runs.
#pragma once

#include "actions.h"
#include "auto_drive.h"
#include "hud_draw.h"
#include "hud_link.h"
#include "hud_mouse.h"
#include "fly_camera.h"
#include "landing.h"
#include "main.h"
#include "route.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <deque>
#include <functional>
#include <string>
#include <vector>

namespace hud {

using draw::kAmber;
using draw::kInk;
using draw::kSoft;
using draw::kTeal;
using draw::kText;
using draw::kWhite;
using draw::Weight;
using hudlink::g_state;
using hudlink::Pending;

inline std::deque<std::function<void()>> jobs;       // for the command fiber
inline std::function<void(const std::string&)> say;  // a message at the top of the screen

struct WeatherType {
    const char* id;
    const char* name;
};
constexpr WeatherType kWeather[] = {
    {"am_clear", "Clear"},           {"am_sunny", "Sunny"},         {"am_scattered_clouds", "Some clouds"},
    {"am_clouds", "Cloudy"},         {"am_overcast", "Overcast"},   {"am_haze", "Haze"},
    {"am_fog", "Fog"},               {"am_drizzle", "Drizzle"},     {"am_rain", "Rain"},
    {"am_heavyrain", "Heavy rain"},  {"am_thunder_storm", "Storm"}, {"am_hurricane", "Hurricane"},
    {"sandstorm", "Sandstorm"},
};
constexpr int kWeatherCount = static_cast<int>(sizeof kWeather / sizeof *kWeather);

enum class View { Closed, Menu, Places, Vehicles, Weapons, Plan };

struct Row {
    std::string icon, label, about, value;
    std::function<void()> run;       // Enter
    std::function<void(int)> step;   // Left and Right, when it has them
    std::function<void()> list;      // Space, when it has a list
    bool live = false;               // the value is something in progress
    int stars = -1;                  // drawn as stars
    int toggle = -1;                 // drawn as a switch
};

struct Menu {
    View view = View::Closed;
    int tab = 0, row = 0;
    ULONGLONG openedAt = 0;
    ULONGLONG turnedAt = 0;        // when this tab or list came up
    View leaving = View::Closed;   // what just closed, while it fades
    ULONGLONG closedAt = 0;
    int vehicle = 0, weapon = 0, wanted = 0;
    int weather = -1;  // kWeather, or the game's own
    bool god = false;
    int pace = 3000;  // an orbit's leg, in milliseconds
    hudlink::Place target{};  // the last place picked, for driving there
    bool hasTarget = false;
    int picked = 0;           // and its row in the list
    int driving = 1;  // autodrive::kStyles
    // The list on screen: places, vehicles or weapons.
    std::string query;
    int group = 0, at = 0;
    int top = 0;          // the first row on screen
    bool follow = true;   // keep the chosen row in the middle; the wheel lets go of that
    // The map: which of its pixels is in the middle and how far in it is, now
    // and where it's on its way to.
    float mapX = 0, mapY = 0, mapZoom = 0, toX = 0, toY = 0, toZoom = 0;
    ULONGLONG mapAt = 0;
    bool spot = false;    // somewhere clicked on the map, rather than a place
    float spotX = 0, spotY = 0;
    std::vector<std::string> groups;
    std::vector<int> found;
    bool stale = true;
    bool forPlan = false;  // the list is for the route being planned: picking one goes back to it
};
inline Menu m;

// ---- Keys -------------------------------------------------------------------
struct Held {
    int key = 0;
    ULONGLONG next = 0;
};
inline std::deque<int> g_pressed;
inline Held g_held;
inline int g_letGo = 0;  // keep this key from the game until it's released

inline bool isPad(int key) { return key >= VK_GAMEPAD_A && key <= VK_GAMEPAD_DPAD_RIGHT; }

// ViceHook calls this for every key change while the game has focus.
inline void onKey(DWORD key, WORD, BYTE, BOOL, BOOL, BOOL wasDown, BOOL isUp) {
    const int k = static_cast<int>(key);
    fly::onKey(key, isUp);
    if (isUp) {
        if (g_held.key == k) g_held.key = 0;
        if (g_letGo == k) g_letGo = 0;
        return;
    }
    if (wasDown) return;
    if (m.view == View::Closed && k != g_state.menuKey) return;
    g_pressed.push_back(k);
    g_held = {k, GetTickCount64() + 380};
}

inline bool up(int k) { return k == VK_UP || k == VK_GAMEPAD_DPAD_UP; }
inline bool down(int k) { return k == VK_DOWN || k == VK_GAMEPAD_DPAD_DOWN; }
inline bool left(int k) { return k == VK_LEFT || k == VK_GAMEPAD_DPAD_LEFT; }
inline bool right(int k) { return k == VK_RIGHT || k == VK_GAMEPAD_DPAD_RIGHT; }
inline bool enter(int k) { return k == VK_RETURN || k == VK_GAMEPAD_A; }
inline bool back(int k) { return k == VK_ESCAPE || k == VK_GAMEPAD_B; }

inline int wrap(int i, int n) { return n <= 0 ? 0 : ((i % n) + n) % n; }

// ---- Small things -----------------------------------------------------------
inline std::string fmt(const char* format, double a) {
    char out[48];
    snprintf(out, sizeof out, format, a);
    return out;
}
inline std::string clock(ULONGLONG ms, bool hundredths) {
    char out[32];
    const unsigned minutes = static_cast<unsigned>(ms / 60000), rest = static_cast<unsigned>(ms % 60000);
    if (hundredths) snprintf(out, sizeof out, "%u:%02u.%02u", minutes, rest / 1000, rest % 1000 / 10);
    else snprintf(out, sizeof out, "%u:%02u", minutes, rest / 1000);
    return out;
}
inline std::string count(size_t n) {
    std::string s = std::to_string(n);
    for (int i = static_cast<int>(s.size()) - 3; i > 0; i -= 3) s.insert(static_cast<size_t>(i), ",");
    return s;
}
inline std::string lower(std::string s) {
    for (char& c : s)
        if (c >= 'A' && c <= 'Z') c = static_cast<char>(c + 32);
    return s;
}
inline bool isRoute(Pending p) { return p == Pending::Route || p == Pending::Orbit; }
inline const char* nameOf(Pending p) {
    return p == Pending::Orbit ? "orbit" : p == Pending::Walk ? "walkthrough" : p == Pending::Drive ? "drive" : "camera route";
}

// Where the player stands, for requests: the app puts it on the scene.
inline std::string position() {
    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!player.valid()) return std::string();
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
    char out[160];
    snprintf(out, sizeof out, "x=%.3f\ny=%.3f\nz=%.3f\nheading=%.5f\n", at.x, at.y, at.z, ENTITY::GET_ENTITY_HEADING(player));
    return out;
}

// ---- Movement ---------------------------------------------------------------
// Things glide to where they belong, as fast at any frame rate.
constexpr ULONGLONG kFadeIn = 180, kFadeOut = 110;
inline float g_frame = 0;  // this frame's length in milliseconds

inline void ease(float& value, float to, float pace = 45.0f) {
    value += (to - value) * (1.0f - std::exp(-g_frame / pace));
    if (std::fabs(to - value) < 0.05f) value = to;
}
// 0 to 1 over `ms` since then, quick first and slowing down.
inline float since(ULONGLONG then, float ms) {
    const float t = std::clamp(static_cast<float>(GetTickCount64() - then) / ms, 0.0f, 1.0f);
    return 1.0f - (1.0f - t) * (1.0f - t);
}
// The highlight behind the chosen row, and how far each row has opened.
struct Moving {
    bool settled = false;  // else it starts where it belongs
    float y = 0, high = 0, lineX = 0, lineW = 0;
    float open[24] = {};
};
inline Moving g_moving;
inline bool g_hadMouse = false;

inline void turnTo(View view) {
    m.view = view;
    m.turnedAt = GetTickCount64();
    g_moving = {};
}
inline void turnTab(int tab) {
    if (tab == m.tab) return;
    m.tab = tab;
    m.row = 0;
    m.turnedAt = GetTickCount64();
    const float x = g_moving.lineX, w = g_moving.lineW;
    g_moving = {};
    g_moving.lineX = x, g_moving.lineW = w;
}

// ---- The mouse --------------------------------------------------------------
// What's on screen says where it can be clicked while it's drawn. The last one
// drawn over a spot is on top.
struct Area {
    float x, y, w, h;
    std::function<void()> click, hover;
    bool repeats = false;  // for as long as the button is held
};
inline std::vector<Area> g_areas;
inline mouse::Frame g_mouse;
inline float g_mouseX = 0, g_mouseY = 0;  // in the HUD's units

inline void hot(float x, float y, float w, float h, std::function<void()> click, std::function<void()> hover = {}) {
    g_areas.push_back({x, y, w, h, std::move(click), std::move(hover)});
}
inline bool over(float x, float y, float w, float h) {
    return g_mouse.on && g_mouseX >= x && g_mouseX < x + w && g_mouseY >= y && g_mouseY < y + h;
}

inline void close() {
    mouse::close();
    if (m.view != View::Closed) m.leaving = m.view, m.closedAt = GetTickCount64();
    m.view = View::Closed;
    g_pressed.clear();
    g_held.key = 0;
}
inline void open() {
    mouse::open();
    turnTo(View::Menu);
    m.leaving = View::Closed;
    m.openedAt = GetTickCount64();
    if (g_state.recording || g_state.pending != Pending::None) m.tab = m.row = 0;
    m.wanted = std::clamp(actions::wanted(), 0, 5);
}

// For whatever only the app can do.
inline bool needsApp() {
    if (g_state.alive) return true;
    say("VIceBench isn't connected. Open it to make scenes.");
    return false;
}
inline void ask(const std::string& action, const std::string& more = std::string()) {
    if (needsApp()) hudlink::ask(action, position() + more);
}

// ---- What the rows do -------------------------------------------------------
inline void startRecording(const char* kind) {
    if (!needsApp()) return;
    // Nothing pressed in the menu may end up in the recording: the menu goes
    // first, and the request waits for the key that asked to be let go.
    close();
    jobs.push_back([kind] {
        for (int i = 0; i < 120 && g_letGo != 0; ++i) WAIT(16);
        hudlink::ask("record", position() + "kind=" + kind + "\n");
    });
}

inline void target(const hudlink::Place& p) {
    m.target = p;
    m.hasTarget = true;
}

inline void goTo(const hudlink::Place& place) {
    target(place);
    close();
    say("Going to " + place.name);
    jobs.push_back([p = place] {
        const Entity player = PLAYER::PLAYER_PED_ID();
        if (!player.valid()) return;
        autodrive::end("teleported away");
        // The camera starts again from where this ends.
        fly::g.away = true;
        fly::leave();
        fly::g.seen = false;
        const Entity vehicle = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
        const landing::Result landed = landing::land(vehicle.valid() ? vehicle : player, Vector3{p.x, p.y, 0.0f}, true, nullptr, false);
        fly::g.away = false;
        if (!landed.ok) return say(p.name + ": " + landed.message);
        if (g_state.alive && !p.id.empty()) hudlink::ask("arrived", position() + "place=" + p.id + "\n");
        say(landed.water ? "You're near " + p.name + ", in the water" : "You're near " + p.name);
    });
}

inline void driveTo(const hudlink::Place& p) {
    target(p);
    if (fly::active()) {  // the player has to be back in the car for that
        fly::g.wanted = false;
        fly::leave();
    }
    std::string why;
    if (autodrive::start(PLAYER::PLAYER_PED_ID(), Vector3{p.x, p.y, 0.0f}, autodrive::kStyles[m.driving].speed,
                         autodrive::kStyles[m.driving].flags, autodrive::kDefaultStopRange, why, true)) {
        say("Driving to " + p.name + ". Steer to take over.");
        close();
    } else {
        why[0] = static_cast<char>(why[0] >= 'a' && why[0] <= 'z' ? why[0] - 32 : why[0]);
        say(why);
    }
}

inline void driveThere() {
    if (autodrive::active()) {
        autodrive::end("stopped");
        return say("Stopped driving");
    }
    if (!m.hasTarget) return say("Pick a place first, then get in a car");
    driveTo(hudlink::Place(m.target));
}

inline void spawnIt(int index) {
    const hudlink::Vehicle v = hudlink::g_vehicles[static_cast<size_t>(index)];
    say("Spawning " + v.name);
    jobs.push_back([v] {
        std::string why;
        if (!actions::spawnAhead(PLAYER::PLAYER_PED_ID(), v.key, why)) return say("Couldn't spawn " + v.name + ": " + why);
        say(v.name + " is in front of you");
        char key[40];
        snprintf(key, sizeof key, "vehicle=%llu\n", static_cast<unsigned long long>(v.key));
        if (g_state.alive) hudlink::ask("setup", key);
    });
}
inline void giveIt(int index) {
    const hudlink::Weapon w = hudlink::g_weapons[static_cast<size_t>(index)];
    jobs.push_back([w] {
        if (!giveWeapon(PLAYER::PLAYER_PED_ID(), w.hash)) return say("The game refused the " + w.name);
        say("You have the " + w.name);
        if (g_state.alive) hudlink::ask("setup", "weapon=" + std::to_string(w.hash) + "\n");
    });
}
inline void setup(const std::string& what) {
    if (g_state.alive) hudlink::ask("setup", what + "\n");
}

inline void openList(View view, bool forPlan = false) {
    turnTo(view);
    m.forPlan = forPlan;
    m.query.clear();
    m.group = 0;
    m.spot = false;
    m.mapZoom = m.toZoom = 0;  // start with all of it
    m.at = view == View::Places ? m.picked : view == View::Vehicles ? m.vehicle : m.weapon;
    m.groups.clear();
    m.stale = m.follow = true;
}

inline void leaveList() {
    turnTo(m.forPlan ? View::Plan : View::Menu);
    m.forPlan = false;
}

// hud_plan.h
inline void openPlan();
inline std::string planned();
inline void planKey(int k);
inline void planVehicle(int index);
inline void planPlace(const hudlink::Place& place);
inline void drawPlan();
inline bool planBack();

inline std::vector<Row> rows() {
    std::vector<Row> out;
    const Row plan{"route", "Plan a route", "Click where it goes on the map, then drive it, walk it or fly the camera along it.", planned(), openPlan, {}, {}};
    if (m.tab == 0) {
        if (g_state.recording) {
            out.push_back({"walk", "Stop recording", "You choose whether to save it next.", "Recording", [] { ask("stop"); }, {}, {}, true});
            return out;
        }
        if (g_state.pending != Pending::None) {
            const bool route = isRoute(g_state.pending);
            const std::string name = nameOf(g_state.pending);
            const char* icon = g_state.pending == Pending::Orbit   ? "orbit"
                               : g_state.pending == Pending::Walk  ? "walk"
                               : g_state.pending == Pending::Drive ? "drive"
                                                                   : "fly";
            out.push_back({icon, "Save " + name + " as a scene",
                           route && g_state.pending == Pending::Route ? "Add stops until you're happy, then keep it to benchmark with any time."
                                                                      : "Keep it, so you can benchmark with it any time.",
                           "Not saved", [] { ask("save"); }, {}, {}, true});
            if (g_state.pending == Pending::Route && !g_state.playing)
                out.push_back({"goto", "Fly the camera", "Off, you walk or drive to each spot, and stops look the way you face.", "", [] { fly::g.wanted = !fly::g.wanted; },
                               [](int) { fly::g.wanted = !fly::g.wanted; }, {}, false, -1, fly::g.wanted ? 1 : 0});
            out.push_back({"preview", g_state.playing ? "Stop preview" : "Preview " + name, "Play it once from the start.",
                           g_state.playing ? "Playing" : "",
                           [route] {
                               if (g_state.playing) return ask("stop_preview");
                               // A replay presses real keys: the menu must not be there to catch them.
                               if (!route) close();
                               ask("preview");
                           },
                           {}, {}, true});
            out.push_back({"discard", "Discard " + name, "Throw it away and start again.", "", [] { ask("discard"); }, {}, {}});
            return out;
        }
        out.push_back(plan);
        out.push_back({"walk", "Record a walkthrough", "Record yourself on foot, then replay it for every benchmark run.", "",
                       [] { startRecording("walk"); }, {}, {}});
        out.push_back({"drive", "Record a drive", "Record your driving, then replay it for every benchmark run.", "",
                       [] { startRecording("drive"); }, {}, {}});
        out.push_back({"fly", "Build a camera route", "Fly to each view and press " + g_state.add + " to add a stop there.", "",
                       [] {
                           if (!needsApp()) return;
                           ask("route");
                           close();
                       },
                       {}, {}});
        out.push_back({"orbit", "Orbit this spot", "Circle the camera around where you stand. Left and right set how slowly.",
                       fmt("%.1f s a stop", m.pace / 1000.0), [] { ask("orbit", "leg_ms=" + std::to_string(m.pace) + "\n"); },
                       [](int d) { m.pace = std::clamp(m.pace + d * 500, 500, 30000); }, {}});
    } else if (m.tab == 1) {
        out.push_back({"places", "Go to a place", "Pick a place from the list, or click anywhere on the map.",
                       hudlink::g_places.empty() ? "" : count(hudlink::g_places.size()) + " places",
                       [] {
                           if (hudlink::g_places.empty()) return say("Open VIceBench once to load the places");
                           openList(View::Places);
                       },
                       {}, {}});
        // Not over one that isn't saved yet, or a recording.
        if (!g_state.recording && g_state.pending == Pending::None) out.push_back(plan);
        const bool driving = autodrive::active();
        out.push_back({"goto", driving ? "Stop driving" : "Drive there",
                       "Your car drives itself to the last place you picked, and gets away while you're wanted.",
                       driving  ? fmt("%.1f km left", autodrive::remaining() / 1000.0)
                       : m.hasTarget ? m.target.name
                                : "No place picked",
                       driveThere, {}, {}, driving});
        out.push_back({"drive", "Driving style",
                       m.driving == 0   ? "Keeps to its lane and stops at red lights."
                       : m.driving == 1 ? "Goes around traffic and runs red lights."
                                        : "Flat out, through anything that isn't a wall.",
                       autodrive::kStyles[m.driving].name, [] { m.driving = wrap(m.driving + 1, autodrive::kStyleCount); },
                       [](int d) { m.driving = wrap(m.driving + d, autodrive::kStyleCount); }, {}});
        out.push_back({"start", "Set camera route start", "The camera route you save next starts from where you stand.", "", [] { ask("start_point"); }, {}, {}});
    } else {
        const int vehicles = static_cast<int>(hudlink::g_vehicles.size()), weapons = static_cast<int>(hudlink::g_weapons.size());
        if (vehicles > 0) {
            m.vehicle = wrap(m.vehicle, vehicles);
            out.push_back({"vehicle", "Spawn a vehicle", "Puts it in front of you. " + std::string(g_mouse.on ? "Click its name for all " : "Space shows all ") + count(hudlink::g_vehicles.size()) + ".",
                           hudlink::g_vehicles[static_cast<size_t>(m.vehicle)].name, [] { spawnIt(m.vehicle); },
                           [vehicles](int d) { m.vehicle = wrap(m.vehicle + d, vehicles); }, [] { openList(View::Vehicles); }});
        }
        if (weapons > 0) {
            m.weapon = wrap(m.weapon, weapons);
            out.push_back({"weapon", "Get a weapon", "Puts it in your hands. " + std::string(g_mouse.on ? "Click its name for all " : "Space shows all ") + count(hudlink::g_weapons.size()) + ".",
                           hudlink::g_weapons[static_cast<size_t>(m.weapon)].name, [] { giveIt(m.weapon); },
                           [weapons](int d) { m.weapon = wrap(m.weapon + d, weapons); }, [] { openList(View::Weapons); }});
        }
        const auto sky = [](int to) {
            m.weather = wrap(to + 1, kWeatherCount + 1) - 1;
            if (m.weather < 0) weather::release();
            else actions::setWeather(kWeather[m.weather].id, true);
            setup(std::string("weather=") + (m.weather < 0 ? "" : kWeather[m.weather].id));
        };
        out.push_back({"weather", "Weather",
                       m.weather < 0 ? "Left and right change it at once. Scenes you save keep it." : "It stays until you change it back to the game's own.",
                       m.weather < 0 ? "The game's own" : kWeather[m.weather].name, [sky] { sky(m.weather + 1); }, [sky](int d) { sky(m.weather + d); }, {}});
        const auto stars = [](int level) {
            m.wanted = std::clamp(level, 0, 5);
            actions::setWanted(PLAYER::PLAYER_PED_ID(), m.wanted);
            setup("wanted=" + std::to_string(m.wanted));
        };
        out.push_back({"wanted", "Wanted level", "Changes at once. Scenes you save start with it.", "", [stars] { stars(m.wanted == 5 ? 0 : m.wanted + 1); },
                       [stars](int d) { stars(m.wanted + d); }, {}, false, m.wanted});
        const auto god = [] {
            m.god = !m.god;
            actions::setInvincible(PLAYER::PLAYER_PED_ID(), m.god);
            setup(m.god ? "invincible=1" : "invincible=0");
        };
        out.push_back({"god", "Invincible", "Nothing hurts you. Scenes you save keep it.", "", god, [god](int) { god(); }, {}, false, -1, m.god ? 1 : 0});
    }
    return out;
}

// ---- Lists ------------------------------------------------------------------
struct Entry {
    std::string name, where;
    const std::string* group;
    bool good = false;
};
inline size_t listSize() {
    return m.view == View::Places ? hudlink::g_places.size() : m.view == View::Vehicles ? hudlink::g_vehicles.size() : hudlink::g_weapons.size();
}
inline Entry entry(int i) {
    const size_t n = static_cast<size_t>(i);
    if (m.view == View::Places) {
        const hudlink::Place& p = hudlink::g_places[n];
        return {p.name, p.kind + (p.group.empty() ? "" : ", " + p.group), &p.group, p.confirmed};
    }
    if (m.view == View::Vehicles) return {hudlink::g_vehicles[n].name, hudlink::g_vehicles[n].group, &hudlink::g_vehicles[n].group};
    return {hudlink::g_weapons[n].name, hudlink::g_weapons[n].group, &hudlink::g_weapons[n].group};
}

inline void search() {
    if (!m.stale) return;
    m.stale = false;
    const int size = static_cast<int>(listSize());
    if (m.groups.empty()) {
        m.groups.push_back(m.view == View::Places ? "All regions" : "All types");
        for (int i = 0; i < size; ++i) {
            const std::string& g = *entry(i).group;
            if (!g.empty() && std::find(m.groups.begin() + 1, m.groups.end(), g) == m.groups.end()) m.groups.push_back(g);
        }
        std::sort(m.groups.begin() + 1, m.groups.end());
    }
    const int was = !m.found.empty() && m.at < static_cast<int>(m.found.size()) ? m.found[static_cast<size_t>(m.at)] : -1;
    (void)was;
    m.found.clear();
    const std::string q = lower(m.query);
    for (int i = 0; i < size; ++i) {
        const Entry e = entry(i);
        if (m.group != 0 && *e.group != m.groups[static_cast<size_t>(m.group)]) continue;
        if (!q.empty() && lower(e.name).find(q) == std::string::npos) continue;
        m.found.push_back(i);
    }
    m.at = std::clamp(m.at, 0, std::max(0, static_cast<int>(m.found.size()) - 1));
}

// ---- The map ----------------------------------------------------------------
// The community map's own picture and how the game's x, y falls on it
// (tools/hud-assets/README.md).
constexpr float kMapW = 2453, kMapH = 3150, kMetres = 6;
constexpr float kFarOut = 0.232f, kCloseUp = 2.4f;
inline float mapX(float gameX) { return (gameX + 10800) / kMetres; }
inline float mapY(float gameY) { return (9900 - gameY) / kMetres; }

// Where Teleport and Drive there go.
inline hudlink::Place chosen() {
    if (!m.spot && m.at < static_cast<int>(m.found.size())) return hudlink::g_places[static_cast<size_t>(m.found[static_cast<size_t>(m.at)])];
    hudlink::Place p{};
    p.name = "the spot you clicked";
    p.x = m.spotX;
    p.y = m.spotY;
    return p;
}

inline void lookAt(float x, float y, float zoom) {
    m.toZoom = std::clamp(zoom, kFarOut, kCloseUp);
    if (!draw::extras().imagePart) m.toZoom = kFarOut;  // can't show a part of it
    // No further than needed: all the way out it's always the whole map.
    const float in = std::clamp((m.toZoom - kFarOut) / 0.2f, 0.0f, 1.0f);
    m.toX = kMapW / 2 + (std::clamp(x, 0.0f, kMapW) - kMapW / 2) * in;
    m.toY = kMapH / 2 + (std::clamp(y, 0.0f, kMapH) - kMapH / 2) * in;
}
inline void showChosen() {
    if (m.view != View::Places || m.toZoom <= kFarOut) return;
    const hudlink::Place p = chosen();
    lookAt(mapX(p.x), mapY(p.y), m.toZoom);
}
inline void zoomNext() {
    const float next = m.toZoom < 0.4f ? 0.5f : m.toZoom < 0.8f ? 0.95f : m.toZoom < 1.5f ? 1.6f : kFarOut;
    const hudlink::Place p = chosen();
    lookAt(mapX(p.x), mapY(p.y), next);
}

inline void listKey(int k) {
    search();
    const bool enters = enter(k);
    if (!enters) m.follow = true;
    if (up(k) || down(k) || left(k) || right(k)) m.spot = false;
    const int n = static_cast<int>(m.found.size());
    const auto shows = [] { showChosen(); };
    if (up(k)) m.at = wrap(m.at - 1, n), shows();
    else if (down(k)) m.at = wrap(m.at + 1, n), shows();
    else if (left(k) || right(k)) {
        m.group = wrap(m.group + (left(k) ? -1 : 1), static_cast<int>(m.groups.size()));
        m.at = 0;
        m.stale = true;
    } else if (k == VK_TAB && m.view == View::Places && draw::extras().imagePart) {
        zoomNext();
    } else if (enters && (n > 0 || (m.view == View::Places && m.spot))) {
        const int picked = n > 0 ? m.found[static_cast<size_t>(m.at)] : m.picked;
        if (m.view == View::Places) {
            m.picked = picked;
            if (m.forPlan) {
                const hudlink::Place place = chosen();
                leaveList();
                return planPlace(place);
            }
            return goTo(chosen());
        }
        const bool vehicle = m.view == View::Vehicles;
        if (m.forPlan) {
            leaveList();
            return planVehicle(picked);
        }
        (vehicle ? m.vehicle : m.weapon) = picked;
        turnTo(View::Menu);
        vehicle ? spawnIt(picked) : giveIt(picked);
    } else if (back(k) || (k == VK_BACK && m.query.empty())) {
        leaveList();
    } else if (k == VK_BACK) {
        while (!m.query.empty() && (static_cast<unsigned char>(m.query.back()) & 0xC0) == 0x80) m.query.pop_back();
        if (!m.query.empty()) m.query.pop_back();
        m.at = 0;
        m.stale = true;
    } else if (!isPad(k)) {
        using ToText = int (*)(DWORD, char*, int);
        static ToText toText = nullptr;
        static bool looked = false;
        if (!looked) draw::look(toText, "keyToText"), looked = true;
        char typed[8] = {};
        if (toText) toText(static_cast<DWORD>(k), typed, sizeof typed);
        else if ((k >= 'A' && k <= 'Z') || (k >= '0' && k <= '9') || k == VK_SPACE) typed[0] = static_cast<char>(k);
        if (static_cast<unsigned char>(typed[0]) < 0x20 || m.query.size() > 40 || (m.query.empty() && typed[0] == ' ')) return;
        m.query += typed;
        m.at = 0;
        m.stale = true;
    }
}

// The keys the hand is on already do the same as the arrows. Not in a list,
// where they're for typing.
inline int asArrow(int k) { return k == 'W' ? VK_UP : k == 'S' ? VK_DOWN : k == 'A' ? VK_LEFT : k == 'D' ? VK_RIGHT : k; }

inline void menuKey(int k) {
    k = asArrow(k);
    std::vector<Row> all = rows();
    const int n = static_cast<int>(all.size());
    m.row = std::clamp(m.row, 0, std::max(0, n - 1));
    if (back(k)) {
        g_letGo = k;
        return close();
    }
    if (k == 'Q' || k == VK_GAMEPAD_LEFT_SHOULDER || k == 'E' || k == VK_GAMEPAD_RIGHT_SHOULDER) {
        turnTab(wrap(m.tab + (k == 'E' || k == VK_GAMEPAD_RIGHT_SHOULDER ? 1 : -1), 3));
        m.row = 0;
        return;
    }
    if (up(k)) m.row = wrap(m.row - 1, n);
    else if (down(k)) m.row = wrap(m.row + 1, n);
    else if (n > 0) {
        const Row row = all[static_cast<size_t>(m.row)];
        if (enter(k)) {
            g_letGo = k;
            row.run();
        } else if ((left(k) || right(k)) && row.step) {
            row.step(left(k) ? -1 : 1);
        } else if (k == VK_SPACE && row.list) {
            row.list();
        }
    }
}

inline void press(int k) {
    if (k == g_state.menuKey) {
        g_letGo = k;
        if (m.view != View::Closed) return close();
        // A replay is pressing keys: opening the menu would hand them to it.
        if (g_state.playing && !isRoute(g_state.pending)) return ask("stop_preview");
        if (!draw::ready()) return say("Open VIceBench once to set up this menu");
        open();
        if (planBack()) turnTo(View::Plan);  // where trying the route out left off
        return;
    }
    if (m.view == View::Menu) menuKey(k);
    else if (m.view == View::Plan) planKey(k);
    else if (m.view != View::Closed) listKey(k);
}

inline void keys() {
    while (!g_pressed.empty()) {
        const int k = g_pressed.front();
        g_pressed.pop_front();
        press(k);
    }
    // Holding an arrow (or Backspace) keeps going, faster in a long list.
    const bool arrows = m.view == View::Menu || m.view == View::Plan;
    const int k = arrows ? asArrow(g_held.key) : g_held.key;
    const ULONGLONG now = GetTickCount64();
    if (m.view != View::Closed && k != 0 && now >= g_held.next && (up(k) || down(k) || left(k) || right(k) || (k == VK_BACK && !arrows && !m.query.empty()))) {
        g_held.next = now + (arrows ? 90 : 45);
        press(k);
    }
}

// ---- Drawing ----------------------------------------------------------------
// `low` is a row's height when it isn't the chosen one. Returns where they end.
inline float drawRows(const std::vector<Row>& all, float x, float y, float low = 56) {
    // Every row's height and the highlight first: it goes under the text.
    float chosenY = y, chosenHigh = low + 22;
    for (int i = 0; i < std::min(24, static_cast<int>(all.size())); ++i) {
        float& open = g_moving.open[i];
        if (g_moving.settled) ease(open, i == m.row ? 1.0f : 0.0f);
        else open = i == m.row ? 1.0f : 0.0f;
        if (i < m.row) chosenY += low + 4 + 22 * open;
        else if (i == m.row) chosenHigh = low + 22 * open;
    }
    if (!g_moving.settled) g_moving.y = chosenY, g_moving.high = chosenHigh;
    g_moving.settled = true;
    ease(g_moving.y, chosenY, 35);
    ease(g_moving.high, chosenHigh, 35);
    if (!all.empty()) draw::picture("row", x - 18, g_moving.y, 518, g_moving.high);
    for (int i = 0; i < static_cast<int>(all.size()); ++i) {
        const Row& r = all[static_cast<size_t>(i)];
        const bool on = i == m.row;
        const float high = i < 24 ? low + 22 * g_moving.open[i] : low, middle = y + high / 2;
        hot(x - 18, y, 518, high, r.run, [i] { m.row = i; });
        draw::picture("icon-" + r.icon + (on ? "-on" : ""), x, middle - 13, 26, 26);

        // The value first: the label gets what's left.
        float edge = x + 484;
        const uint32_t color = r.live && !r.value.empty() ? kAmber : on ? kWhite : kSoft;
        if (r.stars >= 0) {
            for (int s = 0; s < 5; ++s) {
                const float at = edge - 150 + static_cast<float>(s) * 30;
                draw::picture(s < r.stars ? "star-on" : "star-off", at, middle - 12, 24, 24);
                // The last one lit goes out again.
                const int by = s + 1 == r.stars ? -1 : s + 1 - r.stars;
                hot(at - 3, middle - 18, 30, 36, [step = r.step, by] { step(by); }, [i] { m.row = i; });
            }
            edge -= 160;
        } else if (r.toggle >= 0) {
            draw::picture(r.toggle ? "toggle-on" : "toggle-off", edge - 50, middle - 15, 50, 30);
            edge -= 66;
        } else if (r.step) {
            const std::string value = draw::fit(r.value, 140, 17);
            draw::picture(on ? "right" : "right-dim", edge - 16, middle - 8, 16, 16);
            draw::text(value, edge - 92, middle, 17, color, Weight::Medium, draw::kCentre);
            draw::picture(on ? "left" : "left-dim", edge - 184, middle - 8, 16, 16);
            const auto here = [i] { m.row = i; };
            hot(edge - 30, middle - 24, 46, 48, [step = r.step] { step(1); }, here);
            g_areas.back().repeats = true;
            hot(edge - 200, middle - 24, 46, 48, [step = r.step] { step(-1); }, here);
            g_areas.back().repeats = true;
            if (r.list) hot(edge - 154, middle - 24, 124, 48, r.list, here);
            edge -= 196;
        } else if (!r.value.empty()) {
            const std::string value = draw::fit(r.value, 180, 16);
            draw::text(value, edge, middle, 16, color, Weight::Medium, draw::kRight);
            edge -= draw::width(value, 16) + 16;
        }
        const float label = x + 42;
        draw::text(draw::fit(r.label, edge - label, 20, on ? Weight::Bold : Weight::Medium), label, middle, 20, on ? kWhite : kText,
                   on ? Weight::Bold : Weight::Medium);
        y += high + 4;
    }
    return y;
}

inline void drawMenuRows(const std::vector<Row>& all, float x, float y) {
    y = drawRows(all, x, y);
    // What the chosen row does, under the list, where a long line fits.
    if (m.row < static_cast<int>(all.size())) draw::text(draw::fit(all[static_cast<size_t>(m.row)].about, 640, 16), x, y + 24, 16, kSoft);
    float at = x;
    y += 66;
    if (g_mouse.on) {
        const float end = draw::key(g_state.menuLabel, "Close", at, y);
        return hot(at, y - 22, end - at, 44, [] { close(); });
    }
    at = draw::key("Q", "", at, y) - 18;
    at = draw::key("E", "Tabs", at, y);
    if (m.row < static_cast<int>(all.size())) {
        const Row& r = all[static_cast<size_t>(m.row)];
        if (r.step) {
            at = draw::key("\u2190", "", at, y) - 18;
            at = draw::key("\u2192", "Change", at, y);
        }
        if (r.list) at = draw::key("Space", "All", at, y);
    }
    at = draw::key("Enter", "Choose", at, y);
    draw::key(g_state.menuLabel, "Close", at, y);
}

inline void closeButton(float x, float y, std::function<void()> act) {
    if (!g_mouse.on) return;
    const bool under = over(x, y, 40, 40);
    draw::picture("key-1", x, y, 40, 40, under ? 1.0f : 0.6f);
    draw::picture("icon-close", x + 9, y + 9, 22, 22, under ? 1.0f : 0.8f);
    hot(x - 4, y - 4, 48, 48, std::move(act));
}

inline void drawMenu() {
    draw::picture("shade-left", 0, 0, 860, draw::kHigh);
    const float x = 64 - 22 * (1 - since(m.openedAt, kFadeIn));
    hot(0, 0, draw::g_wide, draw::kHigh, [] { close(); });  // the game beside the menu
    hot(0, 0, 620, draw::kHigh, [] {});
    closeButton(x + 446, 56, [] { close(); });
    draw::picture("logo", x - 3, 56, 38, 38);
    draw::text("VI", x + 47, 75, 25, kTeal, Weight::Bold);
    draw::text("ceBench", x + 47 + draw::width("VI", 25, Weight::Bold), 75, 25, kWhite);
    float at = x, lineX = 0, lineW = 0;
    static const char* const kTabs[] = {"Create", "Travel", "Setup"};
    for (int i = 0; i < 3; ++i) {
        const bool on = i == m.tab;
        const float w = draw::width(kTabs[i], 27, on ? Weight::Bold : Weight::Medium);
        draw::text(kTabs[i], at, 137, 27, on || over(at - 14, 108, w + 28, 60) ? kWhite : 0xB9B1C7FFu, on ? Weight::Bold : Weight::Medium);
        hot(at - 14, 108, w + 28, 60, [i] {
            turnTab(i);
        });
        if (on) lineX = at - x, lineW = w;
        at += w + 30;
    }
    if (g_moving.lineW <= 0) g_moving.lineX = lineX, g_moving.lineW = lineW;
    ease(g_moving.lineX, lineX);
    ease(g_moving.lineW, lineW);
    drawRect(draw::X(x + g_moving.lineX), draw::Y(160), draw::X(g_moving.lineW), draw::Y(3), draw::faded(kTeal));
    const std::vector<Row> all = rows();
    m.row = std::clamp(m.row, 0, std::max(0, static_cast<int>(all.size()) - 1));
    // Another tab's rows slide in under the tabs, which stay put.
    const float whole = draw::g_alpha, in = since(m.turnedAt, 160);
    draw::g_alpha = whole * in;
    drawMenuRows(all, x + 14 * (1 - in), 190);
    draw::g_alpha = whole;
    // For lining up a shot or writing a spot down. A camera route's timeline goes there.
    if (isRoute(g_state.pending)) return;
    if (const Entity player = PLAYER::PLAYER_PED_ID(); player.valid()) {
        const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
        draw::text("You're at " + fmt("%.1f", at.x) + ", " + fmt("%.1f", at.y) + ", " + fmt("%.1f", at.z) + ", heading " +
                       fmt("%.2f", ENTITY::GET_ENTITY_HEADING(player)),
                   x, draw::kHigh - 56, 16, kSoft);
    }
}

// The part of the map on screen, in a panel, and how it lies there.
struct Sheet {
    float zoom = 1, left = 0, top = 0;  // the map's own corner, on or off the screen
    float midX = 0, midY = 0;
    float x0 = 0, y0 = 0, x1 = 0, y1 = 0;  // what of the screen shows it
    float X(double x) const { return left + static_cast<float>(x) * zoom; }
    float Y(double y) const { return top + static_cast<float>(y) * zoom; }
    bool shows(float x, float y, float inside = 0) const { return x > x0 + inside && x < x1 - inside && y > y0 + inside && y < y1 - inside; }
};
inline Sheet drawSheet(float x, float y, float w, float h, float foot) {
    draw::picture("map-panel", x, y, w, h);
    // Glide to where it's going, as fast at any frame rate.
    const ULONGLONG now = GetTickCount64();
    if (m.mapZoom <= 0) {
        if (m.toZoom <= 0) lookAt(kMapW / 2, kMapH / 2, kFarOut);
        m.mapX = m.toX, m.mapY = m.toY, m.mapZoom = m.toZoom;
    } else {
        const float k = 1.0f - std::exp(-static_cast<float>(std::min<ULONGLONG>(now - m.mapAt, 100)) / 55.0f);
        m.mapX += (m.toX - m.mapX) * k;
        m.mapY += (m.toY - m.mapY) * k;
        m.mapZoom += (m.toZoom - m.mapZoom) * k;
    }
    m.mapAt = now;
    Sheet s;
    const float zoom = s.zoom = m.mapZoom;
    s.midX = x + w / 2, s.midY = y + (h - foot) / 2;
    const float left = s.left = s.midX - m.mapX * zoom, top = s.top = s.midY - m.mapY * zoom;
    const float inset = zoom > kFarOut + 0.02f ? 14.0f : 0.0f;  // inside the panel's round corners
    s.x0 = std::max(x + inset, left), s.y0 = std::max(y + inset, top);
    s.x1 = std::min(x + w - inset, left + kMapW * zoom), s.y1 = std::min(y + h - inset, top + kMapH * zoom);
    const int id = draw::texture("map");
    if (id >= 0 && s.x1 > s.x0 && s.y1 > s.y0) {
        if (draw::extras().imagePart) {
            draw::extras().imagePart(id, (s.x0 - left) / zoom, (s.y0 - top) / zoom, (s.x1 - s.x0) / zoom, (s.y1 - s.y0) / zoom, draw::X(s.x0),
                                     draw::Y(s.y0), draw::X(s.x1 - s.x0), draw::Y(s.y1 - s.y0), draw::g_alpha);
        } else {
            draw::picture("map", left, top, kMapW * zoom, kMapH * zoom);
        }
        if (inset > 0) draw::picture("map-frame", x, y, w, h);
    }
    return s;
}
inline void zoomSheet(const Sheet& s, float by, float atX, float atY) {
    const float to = std::clamp(m.toZoom * by, kFarOut, kCloseUp);
    const float px = m.toX + (atX - s.midX) / m.toZoom, py = m.toY + (atY - s.midY) / m.toZoom;
    lookAt(px - (atX - s.midX) / to, py - (atY - s.midY) / to, to);
}
// Dragging moves it. True when a press that wasn't a drag was let go.
struct Drag {
    bool pressed = false, moved = false;
    float fromX = 0, fromY = 0, startX = 0, startY = 0;
};
inline bool dragSheet(Drag& d, const Sheet& s, bool begins) {
    if (begins) d = {true, false, g_mouseX, g_mouseY, m.mapX, m.mapY};
    if (d.pressed && g_mouse.down) {
        const float dx = g_mouseX - d.fromX, dy = g_mouseY - d.fromY;
        d.moved = d.moved || std::hypot(dx, dy) > 6;
        if (d.moved && s.zoom > kFarOut + 0.02f) {
            m.mapX = m.toX = std::clamp(d.startX - dx / s.zoom, 0.0f, kMapW);
            m.mapY = m.toY = std::clamp(d.startY - dy / s.zoom, 0.0f, kMapH);
        }
        return false;
    }
    const bool clicked = d.pressed && !d.moved;
    d.pressed = false;
    return clicked;
}
inline void sheetButton(float x, float y, const std::string& label, std::function<void()> act) {
    draw::picture("map-button", x, y, 44, 44);
    if (over(x, y, 44, 44)) draw::picture("key-1", x, y, 44, 44);
    draw::text(label, x + 22, y + 21, 26, kWhite, Weight::Bold, draw::kCentre);
    hot(x, y, 44, 44, std::move(act));
}
// The player, on the map.
inline void drawYou(const Sheet& s, const Vector3& me) {
    const float px = s.X(mapX(me.x)), py = s.Y(mapY(me.y));
    if (!s.shows(px, py, 12)) return;
    draw::picture("you", px - 14, py - 14, 28, 28);
    draw::text("You", px, py + 27, 14, kWhite, Weight::Bold, draw::kCentre);
}
inline void tip(const std::string& words, float x, float w, float y) {
    const std::string name = draw::fit(words, 320, 16);
    const float wide = draw::width(name, 16) + 28, at = std::clamp(g_mouseX - wide / 2, x + 14, x + w - wide - 14);
    const float over = g_mouseY > y + 70 ? g_mouseY - 48 : g_mouseY + 24;
    drawRect(draw::X(at), draw::Y(over), draw::X(wide), draw::Y(32), draw::faded(0x100B1CF0u));
    draw::text(name, at + wide / 2, over + 16, 16, kWhite, Weight::Medium, draw::kCentre);
}

inline void drawMap(float x, float y, float w, float h) {
    const ULONGLONG now = GetTickCount64();
    const Sheet s = drawSheet(x, y, w, h, 60);
    const float zoom = s.zoom, left = s.left, top = s.top, x0 = s.x0, y0 = s.y0, x1 = s.x1, y1 = s.y1;

    const float bar = y + h - 104;
    const bool onMap = over(x0, y0, x1 - x0, y1 - y0) && !over(x + 22, bar, w - 44, 82);
    // The place under the pointer, whether or not its dot is drawn.
    int closest = -1;
    float nearest = 16.0f;
    int shown = 0;
    const bool dots = zoom > 0.4f || m.group || !m.query.empty();
    for (size_t i = 0; i < m.found.size(); ++i) {
        const hudlink::Place& p = hudlink::g_places[static_cast<size_t>(m.found[i])];
        const float px = left + mapX(p.x) * zoom, py = top + mapY(p.y) * zoom;
        if (px < x0 + 5 || px > x1 - 5 || py < y0 + 5 || py > y1 - 5) continue;
        if (onMap) {
            const float d = std::hypot(px - g_mouseX, py - g_mouseY);
            if (d < nearest) nearest = d, closest = static_cast<int>(i);
        }
        if (dots && shown < 250) draw::picture("place", px - 5, py - 5, 10, 10), ++shown;
    }
    const bool any = m.spot || !m.found.empty();
    const hudlink::Place here = any ? chosen() : hudlink::Place{};
    const auto pin = [&](const hudlink::Place& p, float size, float opacity) {
        const float px = left + mapX(p.x) * zoom, py = top + mapY(p.y) * zoom;
        if (px > x0 && px < x1 && py > y0 && py < y1) draw::picture("pin", px - size / 2, py - size / 2, size, size, opacity);
    };
    // Where you are now, then what you've picked: that one's on top.
    const Entity player = PLAYER::PLAYER_PED_ID();
    const Vector3 me = player.valid() ? ENTITY::GET_ENTITY_COORDS(player, FALSE) : Vector3{};
    if (player.valid()) drawYou(s, me);
    // A ring closes in on what was just picked, to lead the eye there.
    static float pickedX = 0, pickedY = 0;
    static ULONGLONG pickedAt = 0;
    if (any && (here.x != pickedX || here.y != pickedY)) pickedX = here.x, pickedY = here.y, pickedAt = now;
    const float landed = since(pickedAt, 320);
    if (any && landed < 1) pin(here, 32 + 56 * (1 - landed), 0.6f * landed);
    if (any) pin(here, 32, 1.0f);
    if (closest >= 0) {
        const hudlink::Place& p = hudlink::g_places[static_cast<size_t>(m.found[static_cast<size_t>(closest)])];
        pin(p, 24, 0.7f);
        tip(p.name, x, w, y);
    }

    // Dragging moves it, a click picks the place there or that very spot, and
    // the wheel zooms in on the pointer.
    static Drag drag;
    if (dragSheet(drag, s, g_mouse.click && onMap) && onMap) {
        if (closest >= 0) {
            m.at = closest;
            m.picked = m.found[static_cast<size_t>(closest)];
            m.spot = false;
            m.follow = true;
        } else {
            m.spot = true;
            m.spotX = (g_mouseX - left) / zoom * kMetres - 10800;
            m.spotY = 9900 - (g_mouseY - top) / zoom * kMetres;
        }
        target(chosen());
    }
    if (onMap && g_mouse.wheel != 0) zoomSheet(s, std::pow(1.35f, static_cast<float>(g_mouse.wheel)), g_mouseX, g_mouseY);
    if (g_mouse.on && draw::extras().imagePart) {
        for (int i = 0; i < 2; ++i) {
            const float bx = x + w - 66, by = y + 22 + static_cast<float>(i) * 52;
            sheetButton(bx, by, i ? "\xE2\x88\x92" : "+", [s, i] { zoomSheet(s, i ? 1 / 1.6f : 1.6f, s.midX, s.midY); });
            if (over(bx, by, 44, 44)) drag.pressed = false;
        }
    }
    if (!any) return;

    draw::picture("map-bar", x + 22, bar, w - 44, 82);
    const float room = w - (g_mouse.on ? 540 : 330);
    draw::text(draw::fit(m.spot ? "The spot you clicked" : here.name, room, 22, Weight::Bold), x + 50, bar + 31, 22, kWhite, Weight::Bold);
    std::string where = here.group;
    if (player.valid()) {
        const double away = std::hypot(here.x - me.x, here.y - me.y);
        const std::string distance = away < 950 ? fmt("%.0f m away", std::round(away / 10) * 10) : fmt("%.1f km away", away / 1000);
        where += (where.empty() ? "" : ", ") + distance;
    }
    draw::text(draw::fit(where, room, 15), x + 50, bar + 58, 15, kSoft);
    // From the driver's seat, driving there is as good a way.
    if (!m.forPlan && g_mouse.on && player.valid() && actions::driving(player).valid()) {
        draw::picture("button", x + w - 440, bar + 14, 196, 54, over(x + w - 440, bar + 14, 196, 54) ? 0.42f : 0.24f);
        hot(x + w - 440, bar + 14, 196, 54, [] {
            if (autodrive::active()) autodrive::end("somewhere else instead");
            driveTo(chosen());
        });
        draw::text("Drive there", x + w - 342, bar + 41, 18, kWhite, Weight::Bold, draw::kCentre);
    }
    const bool under = over(x + w - 232, bar + 14, 196, 54);
    draw::picture("button", x + w - 232, bar + 14, 196, 54, under && g_mouse.down ? 0.72f : !g_mouse.on || under ? 1.0f : 0.88f);
    hot(x + w - 232, bar + 14, 196, 54, [] { m.forPlan ? listKey(VK_RETURN) : goTo(chosen()); });
    draw::text(m.forPlan ? "Add to route" : g_mouse.on ? "Teleport" : "Enter  Teleport", x + w - 134, bar + 41, 18, kInk, Weight::Bold, draw::kCentre);
}

inline void drawList() {
    search();
    const bool places = m.view == View::Places;
    draw::picture("shade-left", 0, 0, places ? draw::g_wide * 1.4f : 860, draw::kHigh);
    const float whole = draw::g_alpha, in = since(m.turnedAt, 160);
    const float x = 64 + 14 * (1 - in);
    draw::g_alpha = whole * in;
    draw::picture("left", x, 67, 22, 22);
    if (!places) hot(620, 0, draw::g_wide - 620, draw::kHigh, [] { leaveList(); });
    hot(x - 14, 48, 300, 60, [] { leaveList(); });
    closeButton(x + 460, 58, [] { close(); });
    draw::text(places ? m.forPlan ? "Add a place" : "Go to a place" : m.view == View::Vehicles ? m.forPlan ? "Choose a vehicle" : "Spawn a vehicle" : "Get a weapon", x + 34, 78, 27, kWhite, Weight::Bold);
    draw::picture("field", x, 122, 500, 54);
    draw::picture("icon-search", x + 18, 138, 22, 22);
    const std::string hint = "Type to search " + count(listSize()) + (places ? " places" : m.view == View::Vehicles ? " vehicles" : " weapons");
    draw::text(m.query.empty() ? hint : m.query, x + 52, 149, 18, m.query.empty() ? kSoft : kWhite);
    if (!m.query.empty())
        drawRect(draw::X(x + 54 + draw::width(m.query, 18)), draw::Y(138), draw::X(2), draw::Y(22), draw::faded(kTeal));

    if (!m.query.empty() && g_mouse.on) {
        draw::picture("icon-close", x + 460, 138, 22, 22, over(x + 448, 126, 46, 46) ? 1.0f : 0.6f);
        hot(x + 448, 126, 46, 46, [] {
            m.query.clear();
            m.at = 0;
            m.stale = m.follow = true;
        });
    }

    const int n = static_cast<int>(m.found.size());
    draw::text(n ? count(static_cast<size_t>(m.at) + 1) + " of " + count(static_cast<size_t>(n)) : "Nothing found", x + 4, 212, 15, kSoft);
    const std::string group = draw::fit(m.groups[static_cast<size_t>(m.group)], 210, 17);
    draw::picture("right", x + 480, 204, 16, 16);
    draw::text(group, x + 364, 212, 17, kWhite, Weight::Medium, draw::kCentre);
    draw::picture("left", x + 232, 204, 16, 16);
    hot(x + 466, 190, 46, 44, [] { listKey(VK_RIGHT); });
    hot(x + 218, 190, 46, 44, [] { listKey(VK_LEFT); });

    constexpr int kShown = 7;
    if (over(0, 184, x + 540, 540) && g_mouse.wheel != 0) {
        m.top -= g_mouse.wheel * 3;
        m.follow = false;
    }
    if (m.follow) m.top = m.at - 3;
    const int from = m.top = std::clamp(m.top, 0, std::max(0, n - kShown));
    float y = 240;
    if (n > 0 && !(places && m.spot)) {
        // Glides along the list, but only to somewhere near.
        const float to = static_cast<float>(m.at - from) * 68;
        if (!g_moving.settled || std::fabs(to - g_moving.y) > 68 * kShown) g_moving.y = to;
        g_moving.settled = true;
        ease(g_moving.y, to, 30);
        if (g_moving.y > -34 && g_moving.y < 68 * kShown - 34) draw::picture("row-place", x - 18, 240 + g_moving.y, 518, 64);
    }
    for (int i = from; i < std::min(n, from + kShown); ++i, y += 68) {
        const Entry e = entry(m.found[static_cast<size_t>(i)]);
        const bool on = i == m.at && !(places && m.spot);
        const bool under = over(x - 18, y, 518, 66);
        if (under && !on) draw::picture("row-place", x - 18, y, 518, 64, 0.45f);
        hot(x - 18, y, 518, 68, [i, places, chosen = on] {
            // The map shows a place first; a second click goes there.
            m.at = i;
            m.follow = false;
            if (!places) return listKey(VK_RETURN);
            const bool again = chosen && !m.spot;
            m.spot = false;
            m.picked = m.found[static_cast<size_t>(i)];
            target(hudlink::g_places[static_cast<size_t>(m.picked)]);
            if (again) return listKey(VK_RETURN);
            showChosen();
        });
        const float room = e.good ? 340.0f : 460.0f;
        draw::text(draw::fit(e.name, room, 19, on ? Weight::Bold : Weight::Medium), x, y + 22, 19, on ? kWhite : kText, on ? Weight::Bold : Weight::Medium);
        draw::text(draw::fit(e.where, room, 15), x, y + 45, 15, kSoft);
        if (e.good) {
            draw::picture("check", x + 382, y + 23, 18, 18);
            draw::text("Confirmed", x + 482, y + 32, 15, draw::kGood, Weight::Medium, draw::kRight);
        }
    }
    if (n > kShown) {
        // How far down the list this is.
        const float track = 7 * 68 - 4, part = std::max(28.0f, track * kShown / static_cast<float>(n));
        const float down = (track - part) * static_cast<float>(from) / static_cast<float>(n - kShown);
        drawRect(draw::X(x + 512), draw::Y(240 + down), draw::X(4), draw::Y(part), draw::faded(0xFFFFFF55u));
    }
    if (n == 0) draw::text("Try a shorter name, or another " + std::string(places ? "region." : "type."), x, 268, 18, 0xE2DBEEFFu);
    float at = x;
    if (!g_mouse.on) at = draw::key("Enter", m.forPlan ? "Choose" : places ? "Go" : "Get it", at, 750);
    if (places && draw::extras().imagePart) at = draw::key(g_mouse.on ? "Scroll" : "Tab", g_mouse.on ? "Zoom, drag to move" : "Zoom", at, 750);
    draw::key("Esc", "Back", at, 750);
    if (places) {
        const float w = std::min(850.0f, draw::g_wide - 64 - 640);
        if (w > 380) {
            drawMap(draw::g_wide - 64 - w, 56, w, 788);
            draw::text("Map: gtadb.org, CC BY 4.0, recolored", x, 806, 14, kSoft);
        }
    }
    draw::g_alpha = whole;
}

}  // namespace hud
#include "hud_plan.h"
namespace hud {

inline void drawTimeline() {
    const float w = draw::g_wide, floor = draw::kHigh;
    draw::picture("shade-foot", 0, floor - 330, w, 330);
    ULONGLONG total = 0;
    for (const int leg : g_state.legs) total += static_cast<ULONGLONG>(std::max(0, leg));
    const ULONGLONG played = std::min<ULONGLONG>(total, GetTickCount64() - g_state.playingSince);
    const char* name = g_state.pending == Pending::Orbit ? "Orbit" : "Camera route";
    draw::text(g_state.playing ? "Preview" : std::string(name) + ", not saved", 64, floor - 134, 16, kAmber);
    draw::text(clock(g_state.playing ? played : total, true), 64, floor - 96, 46, kWhite, Weight::Medium);
    draw::text(std::to_string(g_state.stops) + (g_state.stops == 1 ? " stop" : " stops"), 64, floor - 58, 16, kSoft);

    const float x = 310, length = w - 78 - x, y = floor - 130;
    if (total == 0) {
        draw::text(std::string(fly::active() ? "Fly" : "Go") + (g_state.stops == 0 ? " to your first view and press " + g_state.add : " to the next one and press " + g_state.add + " again"), x, y, 18,
                   0xE2DBEEFFu);
    } else {
        draw::picture("track", x, y - 2, length, 4);
        ULONGLONG at = 0;
        const size_t legs = g_state.legs.size();
        draw::picture("stop", x - 11, y - 11, 22, 22);
        for (size_t i = 0; i < legs; ++i) {
            const float from = x + length * static_cast<float>(at) / static_cast<float>(total);
            at += static_cast<ULONGLONG>(std::max(0, g_state.legs[i]));
            const float to = x + length * static_cast<float>(at) / static_cast<float>(total);
            const bool last = i + 1 == legs;
            if (to - from > 58) {
                char label[24];
                snprintf(label, sizeof label, "%.4g s", g_state.legs[i] / 1000.0);
                draw::text(label, (from + to) / 2, y - 24, 15, last ? 0xFFDC97FFu : kSoft, last ? Weight::Bold : Weight::Medium, draw::kCentre);
            }
            const float size = last ? 28.0f : 22.0f;
            draw::picture(last ? "stop-last" : "stop", to - size / 2, y - size / 2, size, size);
        }
        if (g_state.playing) draw::picture("playhead", x + length * static_cast<float>(played) / static_cast<float>(total) - 21, y - 21, 42, 42);
    }
    const float keys = floor - 72;
    if (fly::active() && m.view == View::Closed) {
        float by = draw::key("W A S D", "Fly", x - 8, floor - 206);
        by = draw::key("Q", "", by, floor - 206) - 18;
        by = draw::key("E", "Down, up", by, floor - 206);
        by = draw::key("Shift", "Faster", by, floor - 206);
        draw::key("Wheel", fmt("%.3g m/s", fly::g.pace), by, floor - 206);
    }
    float at = x - 8;
    if (!g_state.playing) {
        at = draw::key(g_state.add, "Add stop", at, keys);
        if (g_state.stops > 0) at = draw::key(g_state.undo, "Undo", at, keys);
        if (total > 0) {
            at = draw::key(g_state.longer, "More time", at, keys);
            at = draw::key(g_state.shorter, "Less time", at, keys);
        }
    }
    if (m.view == View::Closed) draw::key(g_state.menuLabel, "Preview or save", at, keys);
}

inline void drawRecording() {
    const std::string time = clock(GetTickCount64() - g_state.recordingSince, false);
    const float x = draw::g_wide / 2 - 320, middle = draw::kHigh - 88;
    draw::picture("recording", x, middle - 36, 640, 72);
    draw::picture("record", x + 28, middle - 11, 22, 22);
    draw::text("Recording", x + 66, middle, 18, kWhite);
    draw::text(time, x + 180, middle, 28, kWhite);
    draw::key(g_state.menuLabel, "Stop, then save or discard", x + 276, middle);
}

// Carries out this frame's mouse, on what was just drawn.
inline void useMouse() {
    if (!g_mouse.on || m.view == View::Closed) return;
    if (g_mouse.back) {
        if (m.view == View::Plan) return;  // on its map that takes a point away
        return m.view == View::Menu ? close() : leaveList();
    }
    const Area* clicked = nullptr;
    const Area* hovered = nullptr;
    for (const Area& a : g_areas) {
        if (!over(a.x, a.y, a.w, a.h)) continue;
        if (a.click) clicked = &a;
        if (a.hover) hovered = &a;
    }
    // Only when it moves, so it doesn't fight the arrow keys.
    if ((g_mouse.moved || g_mouse.click) && hovered) hovered->hover();
    static ULONGLONG again = 0;
    const ULONGLONG now = GetTickCount64();
    if (!clicked || !(g_mouse.click || (clicked->repeats && g_mouse.down && now >= again))) return;
    again = now + (g_mouse.click ? 380 : 90);
    const std::function<void()> act = clicked->click;  // it may well change what's on screen
    act();
}

inline void drawView() { m.view == View::Menu ? drawMenu() : m.view == View::Plan ? drawPlan() : drawList(); }

// Once a frame, on the drawing fiber. `cameraFlying`: the plugin's own camera
// is on, for a preview or a run.
inline void tick() {
    hudlink::tick();
    if (hudlink::g_unanswered) {
        hudlink::g_unanswered = false;
        say("VIceBench didn't answer. Is it still open?");
    }
    g_mouse = mouse::read();
    static ULONGLONG last = 0;
    g_frame = static_cast<float>(std::min<ULONGLONG>(GetTickCount64() - last, 100));
    last = GetTickCount64();
    if (g_state.hidden) {
        if (m.view != View::Closed) close();
        m.leaving = View::Closed;  // a benchmark's about to start: gone at once
        g_pressed.clear();
        return;
    }
    // The Create tab's rows change with what's going on. Start at the top of
    // the new ones, or an Enter meant for the old row could land on Discard.
    static int before = 0;
    const int doing = static_cast<int>(g_state.pending) * 2 + (g_state.recording ? 1 : 0);
    if (doing != before && m.tab == 0) m.row = 0;
    before = doing;
    keys();
    // The menu's keys stay out of the game, and so does the one that closed it
    // until it's let go: a held Esc would open the pause menu.
    if (m.view != View::Closed) blockGameInput(VH_BLOCK_KEYBOARD | VH_BLOCK_PAD_NAV);
    else if (g_letGo != 0) isPad(g_letGo) ? blockGameInput(VH_BLOCK_PAD_NAV) : blockGameKey(g_letGo);

    const bool route = isRoute(g_state.pending);
    if (m.leaving != View::Closed && GetTickCount64() - m.closedAt >= kFadeOut) m.leaving = View::Closed;
    if (m.view == View::Closed && m.leaving == View::Closed && !route && !g_state.recording) return;
    if (!draw::ready()) return;
    draw::loadFonts();
    draw::measureScreen();
    g_mouseX = g_mouse.x * draw::g_wide;
    g_mouseY = g_mouse.y * draw::kHigh;
    g_areas.clear();
    if (m.view == View::Closed && m.leaving != View::Closed) {
        // Drawn once more as it was, on its way out. Nothing on it can be clicked.
        g_mouse = {};
        g_mouse.on = g_hadMouse;
        g_mouseX = g_mouseY = -1;
        draw::g_alpha = 1.0f - since(m.closedAt, static_cast<float>(kFadeOut));
        m.view = m.leaving;
        drawView();
        m.view = View::Closed;
        g_areas.clear();
        g_mouse.on = false;
    } else if (m.view != View::Closed) {
        g_hadMouse = g_mouse.on;
        draw::g_alpha = since(m.openedAt, static_cast<float>(kFadeIn));
        drawView();
    }
    draw::g_alpha = 1.0f;
    if (route && (m.view == View::Closed || m.view == View::Menu)) drawTimeline();
    if (g_state.recording) drawRecording();
    // As large as Windows' own at 1080p. Its tip is a little inside the picture.
    if (g_mouse.on && g_mouse.draw && m.view != View::Closed) draw::picture("pointer", g_mouseX - 1.7f, g_mouseY - 1.7f, 15.75f, 18);
    useMouse();
}

}  // namespace hud
