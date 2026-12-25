// ViceBench Natives: a minimal standalone ViceHook plugin (NOT a Kerosene
// addon -- it works with or without Kerosene installed) that drives the game's
// own script natives directly: teleport, weather, wanted level, god mode,
// re-equipping a previously captured weapon, a scripted freecam,
// short-lived in-game status toasts, the in-game menu (hud.h), and handing the player's current
// vehicle off to the game's own AI driver. This is
// the "no memory offsets needed" path: ViceHook calls the game's own native
// function table by 64-bit hash id, the same mechanism Script Hook V uses
// for GTA V, and the same one Kerosene itself and every other ViceHook
// plugin is built on -- not a raw memory read/write anywhere in this file.
//
// Confidence varies per native (see the comment on each call below, and
// natives.h's own header: verified-* was checked in game, guide is a
// third-party name that's unchecked). Test each action once in a safe spot
// before trusting it in a recorded scene.
//
// Protocol: polls vicebench-command.json next to this .asi for one
// command, runs it, writes vicebench-result.json, deletes the command
// file. Right after consuming a command it also drops vicebench-ack.json
// (a bare timestamp, no result expected back), so vicebench can tell
// "never loaded" from "loaded but stuck" when a command times out.
// vicebench owns the file format; this plugin only ever touches those
// three files plus the natives it calls -- nothing else on disk, no
// game files, no other process.
//
// Build with build.bat (set VICEHOOK_SDK to your ViceHook SDK checkout
// first), then copy ViceBenchNatives.asi into the game's mods folder.
#include "main.h"
#include "natives.h"
#include "actions.h"
#include "auto_drive.h"
#include "auto_walk.h"
#include "freecam.h"
#include "hud.h"
#include "landing.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <string>
#include <utility>
#include <vector>

// GetAsyncKeyState (used by freecam.h's F10 failsafe) lives in
// user32.lib, which build.bat's link line doesn't add by default (it only
// links ViceHook.lib) -- pulled in here instead of touching the build
// script, so the link step doesn't need a separate /link user32.lib flag.
#pragma comment(lib, "user32.lib")

namespace {
HMODULE g_module = nullptr;

// In-game toasts: short-lived on-screen lines (vicebench's own toast system
// only reaches the app window, which the player usually isn't looking at
// while flying a freecam route) -- added via the `show_toast` command below
// so vicebench can confirm things like "waypoint 3 added" without the player
// alt-tabbing to check. Drawn every frame: they're
// pass/fail feedback for an action the player just took. GetTickCount64 (not a
// game native) times the fade-out -- it's wall-clock, not game-paused-aware,
// but a few seconds' drift while the pause menu is open doesn't matter here.
constexpr ULONGLONG kToastDurationMs = 3000;
constexpr size_t kMaxToasts = 4;  // oldest drops off first if they stack up
std::vector<std::pair<std::string, ULONGLONG>> g_toasts;  // (text, expiresAtMs)

void pushToast(const std::string& text) {
    g_toasts.emplace_back(text, GetTickCount64() + kToastDurationMs);
    if (g_toasts.size() > kMaxToasts) {
        g_toasts.erase(g_toasts.begin());
    }
}

void drawToasts() {
    if (g_toasts.empty()) return;
    const ULONGLONG now = GetTickCount64();
    // Drop expired entries first so the stack re-packs upward instead of
    // leaving a gap where an expired line used to be.
    g_toasts.erase(
        std::remove_if(g_toasts.begin(), g_toasts.end(),
                        [now](const auto& t) { return t.second <= now; }),
        g_toasts.end());
    float y = 72;
    for (const auto& toast : g_toasts) {
        if (draw::ready()) {
            draw::loadFonts();
            // Drops in, and fades at the end.
            const float left = static_cast<float>(toast.second - now), age = static_cast<float>(kToastDurationMs) - left;
            const float in = std::clamp(age / 160.0f, 0.0f, 1.0f), at = y - 14 * (1 - in) * (1 - in);
            draw::g_alpha = std::min(in, std::clamp(left / 260.0f, 0.0f, 1.0f));
            draw::picture("toast", draw::g_wide / 2 - 320, at - 28, 640, 56);
            draw::text(draw::fit(toast.first, 580, 18), draw::g_wide / 2, at, 18, draw::kWhite, draw::Weight::Medium, draw::kCentre);
            draw::g_alpha = 1.0f;
        } else {
            // The app hasn't put the HUD's pictures here: plain text.
            drawText(toast.first.c_str(), 0.5f, y / draw::kHigh, 0.022f, 0xFFFFFFFFu, 1);
        }
        y += 64;
    }
}


// GetModuleFileNameA returns the string length written to `path` (excluding
// the terminator) on success, 0 on failure, and on a too-small buffer returns
// `capacity` with the buffer truncated but NOT guaranteed null-terminated
// (pre-Vista behavior; harmless here since MAX_PATH is the buffer size, but
// cheap to guard anyway). Any of those failure/truncation cases must not
// fall through to building a path from a garbage or truncated buffer -- an
// empty folder would make every file this plugin touches resolve against the
// process's current working directory instead of next to the .asi, which is
// a silent wrong-location bug, not a crash, so it's worth logging.
std::string ownFolder() {
    char path[MAX_PATH] = {};
    const DWORD len = GetModuleFileNameA(g_module, path, sizeof path);
    if (len == 0 || len >= sizeof path) {
        OutputDebugStringA(
            "ViceBenchNatives: GetModuleFileNameA failed or truncated the module path; "
            "command/result/ack files will not be found next to the .asi\n");
        return std::string();
    }
    const std::string s(path, len);
    const size_t slash = s.find_last_of("\\/");
    return slash == std::string::npos ? std::string() : s.substr(0, slash + 1);
}

// The same folder in UTF-8, which is what ViceHook's picture and font calls
// take. fopen wants the other one.
std::string ownFolderUtf8() {
    wchar_t path[MAX_PATH] = {};
    const DWORD len = GetModuleFileNameW(g_module, path, MAX_PATH);
    if (len == 0 || len >= MAX_PATH) return ownFolder();
    char out[MAX_PATH * 3] = {};
    if (WideCharToMultiByte(CP_UTF8, 0, path, -1, out, sizeof out, nullptr, nullptr) == 0) return ownFolder();
    const std::string s(out);
    const size_t slash = s.find_last_of("\\/");
    return slash == std::string::npos ? std::string() : s.substr(0, slash + 1);
}

// Escape a string for embedding inside a hand-built JSON string literal:
// `action` (and other fields echoed back into vicebench-result.json) come
// from the external command file, so a stray quote, backslash, or control
// character must not be allowed to produce malformed JSON or splice extra
// keys into the result.
std::string jsonEscape(const std::string& s) {
    std::string out;
    out.reserve(s.size() + 8);
    for (const unsigned char c : s) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (c < 0x20) {
                    char buf[8];
                    snprintf(buf, sizeof buf, "\\u%04x", c);
                    out += buf;
                } else {
                    out += static_cast<char>(c);
                }
        }
    }
    return out;
}

// A tiny, deliberately narrow JSON field reader -- just enough for this
// plugin's own flat command format, not a general parser. Keeps this
// plugin's only dependency the ViceHook SDK itself.
bool readField(const std::string& json, const char* key, std::string& out) {
    const std::string needle = std::string("\"") + key + "\"";
    const size_t k = json.find(needle);
    if (k == std::string::npos) return false;
    const size_t colon = json.find(':', k + needle.size());
    if (colon == std::string::npos) return false;
    size_t i = colon + 1;
    while (i < json.size() && (json[i] == ' ' || json[i] == '\t')) ++i;
    if (i >= json.size()) return false;
    if (json[i] == '"') {
        const size_t end = json.find('"', i + 1);
        if (end == std::string::npos) return false;
        out = json.substr(i + 1, end - i - 1);
        return true;
    }
    size_t end = i;
    while (end < json.size() && (std::isdigit(static_cast<unsigned char>(json[end])) || json[end] == '-' || json[end] == '.' ||
                                  json[end] == 't' || json[end] == 'r' || json[end] == 'u' || json[end] == 'e' || json[end] == 'f' ||
                                  json[end] == 'a' || json[end] == 'l' || json[end] == 's')) {
        ++end;
    }
    if (end == i) return false;
    out = json.substr(i, end - i);
    return true;
}

bool readFile(const std::string& path, std::string& out) {
    FILE* f = fopen(path.c_str(), "rb");
    if (!f) return false;
    char buf[4096];
    out.clear();
    size_t n;
    while ((n = fread(buf, 1, sizeof buf, f)) > 0) out.append(buf, n);
    fclose(f);
    return true;
}

void writeResult(const std::string& path, bool ok, const std::string& message) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"ok\":%s,\"message\":\"%s\"}\n", ok ? "true" : "false", jsonEscape(message).c_str());
    fclose(f);
    remove(path.c_str());
    rename(tmp.c_str(), path.c_str());
}

// Fire-and-forget acknowledgment: written the instant a command file is
// consumed, before the command itself runs. No result is ever expected
// back -- vicebench just checks this file exists on a timeout, so an ack
// means "loaded and saw the command, then got stuck" rather than "never
// loaded at all". Same atomic tmp+rename pattern as the results.
void writeAck(const std::string& path) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"consumed_at\":%lld}\n", static_cast<long long>(std::time(nullptr)));
    fclose(f);
    remove(path.c_str());
    rename(tmp.c_str(), path.c_str());
}

void writePositionResult(const std::string& path, float x, float y, float z, float heading, uint64_t vehicle) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"ok\":true,\"x\":%.3f,\"y\":%.3f,\"z\":%.3f,\"heading\":%.5f", x, y, z, heading);
    // A string: 64 bits don't survive being a JSON number.
    if (vehicle) fprintf(f, ",\"vehicle\":\"%llu\"", static_cast<unsigned long long>(vehicle));
    // The camera being flown is where a stop goes, rather than the player it left.
    if (fly::active()) {
        const freecam::Pose& cam = freecam::g.now;
        fprintf(f, ",\"cam_x\":%.3f,\"cam_y\":%.3f,\"cam_z\":%.3f,\"cam_pitch\":%.3f,\"cam_yaw\":%.3f", cam.at.x, cam.at.y, cam.at.z, cam.pitch, cam.yaw);
    }
    fputs("}\n", f);
    fclose(f);
    remove(path.c_str());
    rename(tmp.c_str(), path.c_str());
}

void writeLandingResult(const std::string& path, const Vector3& at, float heading, bool water, const std::string& message) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"ok\":true,\"x\":%.3f,\"y\":%.3f,\"z\":%.3f,\"heading\":%.5f,\"water\":%s,\"message\":\"%s\"}\n", at.x, at.y, at.z,
            heading, water ? "true" : "false", jsonEscape(message).c_str());
    fclose(f);
    remove(path.c_str());
    rename(tmp.c_str(), path.c_str());
}

void writeDriveResult(const std::string& path, bool active, float remaining, const std::string& status) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"ok\":true,\"active\":%s,\"remaining\":%.1f,\"status\":\"%s\"}\n", active ? "true" : "false", remaining,
            jsonEscape(status).c_str());
    fclose(f);
    remove(path.c_str());
    rename(tmp.c_str(), path.c_str());
}

void writeSurveyResult(const std::string& path, float z, float top) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"ok\":true,\"z\":%.2f,\"top\":%.2f}\n", z, top);
    fclose(f);
    remove(path.c_str());
    rename(tmp.c_str(), path.c_str());
}

// `next`: the "next_" fields, for the pose after this one.
bool readPose(const std::string& json, freecam::Pose& out, bool next = false) {
    const auto number = [&](const char* key, float& to) {
        std::string text;
        if (!readField(json, next ? (std::string("next_") + key).c_str() : key, text)) return false;
        to = static_cast<float>(atof(text.c_str()));
        return true;
    };
    number("roll", out.roll);
    out.watches = number("look_x", out.spot.x) && number("look_y", out.spot.y) && number("look_z", out.spot.z);
    if (next) return number("x", out.at.x) && number("y", out.at.y) && number("z", out.at.z) && number("pitch", out.pitch) && number("yaw", out.yaw);
    std::string x, y, z, pitch, yaw;
    if (!readField(json, "x", x) || !readField(json, "y", y) || !readField(json, "z", z)) return false;
    out.at.x = static_cast<float>(atof(x.c_str()));
    out.at.y = static_cast<float>(atof(y.c_str()));
    out.at.z = static_cast<float>(atof(z.c_str()));
    out.pitch = readField(json, "pitch", pitch) ? static_cast<float>(atof(pitch.c_str())) : 0.0f;
    out.yaw = readField(json, "yaw", yaw) ? static_cast<float>(atof(yaw.c_str())) : 0.0f;
    return true;
}

void runCommand(const std::string& json, const std::string& resultPath) {
    std::string action;
    if (!readField(json, "action", action)) {
        writeResult(resultPath, false, "no action field");
        return;
    }

    // Most actions drive the player ped, so they need one to exist. Those
    // that don't (set_weather, say) must keep working during a loading
    // screen or before the ped spawns, so the validity gate is per-action
    // rather than a global early-return -- a global gate would silently fail
    // those ped-free commands whenever no ped is up yet.
    // freecam_stop must keep working even with no valid player ped (an edge
    // case freecam::stop() itself guards for) -- otherwise a lost ped would
    // leave the scripted camera rendering forever with no way to clear it
    // through the command protocol (the F10 failsafe still would, since it
    // doesn't gate on the ped at all).
    const bool pedFree =
        (action == "set_weather" || action == "freecam_stop" || action == "show_toast" ||
         action == "drive_stop" || action == "get_drive" || action == "walk_stop" || action == "get_walk");
    const Entity player = PLAYER::PLAYER_PED_ID();  // verified-medium
    if (!pedFree && !player.valid()) {
        writeResult(resultPath, false, "no player ped yet");
        return;
    }

    if (action == "teleport") {
        // landing.h holds the player until the ground there has loaded, so
        // this can take a few seconds. "ground": true means the height isn't
        // known: find it, and bring the player's vehicle along.
        std::string xs, ys, zs, hs, groundStr;
        const bool seekGround = readField(json, "ground", groundStr) && groundStr == "true";
        if (!readField(json, "x", xs) || !readField(json, "y", ys) || (!readField(json, "z", zs) && !seekGround)) {
            writeResult(resultPath, false, "teleport needs x, y, z (or x, y and ground)");
            return;
        }
        Vector3 pos{};
        pos.x = static_cast<float>(atof(xs.c_str()));
        pos.y = static_cast<float>(atof(ys.c_str()));
        pos.z = static_cast<float>(atof(zs.c_str()));
        float heading = 0.0f;
        const bool hasHeading = readField(json, "heading", hs);
        if (hasHeading) heading = static_cast<float>(atof(hs.c_str()));
        autodrive::end("teleported away");
        autowalk::end("teleported away");
        // "on_foot": without the vehicle, for a scene that walks.
        std::string footStr;
        const bool onFoot = readField(json, "on_foot", footStr) && footStr == "true";
        // Never a jump under a flying camera's frozen ped into a vehicle.
        const Entity vehicle = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
        const Entity& mover = seekGround && !onFoot && !freecam::active() && vehicle.valid() ? vehicle : player;
        const landing::Result landed = landing::land(mover, pos, seekGround, hasHeading ? &heading : nullptr, freecam::active());
        if (!landed.ok) {
            writeResult(resultPath, false, landed.message);
            return;
        }
        writeLandingResult(resultPath, landed.at, ENTITY::GET_ENTITY_HEADING(mover), landed.water, landed.message);
    } else if (action == "set_weather") {
        std::string name, frozenStr;
        if (!readField(json, "name", name)) {
            writeResult(resultPath, false, "set_weather needs name (a weather type id from weather_types.inc, e.g. am_clear)");
            return;
        }
        actions::setWeather(name, readField(json, "frozen", frozenStr) && frozenStr == "true");
        // The game says what it shows a moment later.
        bool shows = false;
        for (int waited = 0; waited < 1500 && !(shows = weather::taken()); waited += 100) WAIT(100);
        writeResult(resultPath, true, shows ? "weather set" : "the game kept its own weather");
    } else if (action == "clear_wanted_level") {
        PLAYER::CLEAR_PLAYER_WANTED_LEVEL(player);  // verified-medium
        writeResult(resultPath, true, "wanted level cleared");
    } else if (action == "set_wanted_level") {
        std::string levelStr;
        if (!readField(json, "level", levelStr)) {
            writeResult(resultPath, false, "set_wanted_level needs level");
            return;
        }
        actions::setWanted(player, atoi(levelStr.c_str()));
        writeResult(resultPath, true, "wanted level set");
    } else if (action == "get_wanted_level") {
        const int level = actions::wanted();
        const std::string tmp = resultPath + ".tmp";
        FILE* f = fopen(tmp.c_str(), "wb");
        if (!f) {
            writeResult(resultPath, false, "couldn't write result file");
            return;
        }
        fprintf(f, "{\"ok\":true,\"wanted_level\":%d}\n", level);
        fclose(f);
        remove(resultPath.c_str());
        rename(tmp.c_str(), resultPath.c_str());
    } else if (action == "get_position") {
        // At the wheel it's the vehicle's own position, and which one it is.
        const Entity car = actions::driving(player);
        const Vector3 at = ENTITY::GET_ENTITY_COORDS(car.valid() ? car : player, FALSE);
        writePositionResult(resultPath, at.x, at.y, at.z, ENTITY::GET_ENTITY_HEADING(car.valid() ? car : player),
                            car.valid() ? actions::modelOf(car) : 0);
    } else if (action == "seat_in_vehicle") {
        std::string model, xs, ys, zs, hs, why;
        // "road": x and y came off a map. Start on the road there.
        std::string roadStr;
        const bool onRoad = readField(json, "road", roadStr) && roadStr == "true";
        if (!readField(json, "model", model) || !readField(json, "x", xs) || !readField(json, "y", ys) ||
            (!readField(json, "z", zs) && !onRoad) || !readField(json, "heading", hs)) {
            writeResult(resultPath, false, "seat_in_vehicle needs model, x, y, z, heading (or road instead of z)");
            return;
        }
        if (freecam::active()) {
            writeResult(resultPath, false, "not while the camera is detached");
            return;
        }
        autodrive::end("moved to a scene's start");
        autowalk::end("moved to a scene's start");
        Vector3 at{static_cast<float>(atof(xs.c_str())), static_cast<float>(atof(ys.c_str())), static_cast<float>(atof(zs.c_str()))};
        float heading = static_cast<float>(atof(hs.c_str()));
        const Entity mine = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
        const bool ok = (!onRoad || autodrive::roadStart(mine.valid() ? mine : player, at.x, at.y, heading, &at, &heading, why)) &&
                        actions::seat(player, strtoull(model.c_str(), nullptr, 10), at, heading, why);
        writeResult(resultPath, ok, ok ? "at the wheel" : why);
    } else if (action == "show_toast") {
        // Plain readField (no escaping) means the text itself must stay free
        // of double quotes -- vicebench only ever sends short, pre-formatted
        // status lines here (e.g. "Waypoint 3 added"), never arbitrary player
        // input, so that's a given rather than a validated constraint.
        std::string text;
        if (!readField(json, "text", text)) {
            writeResult(resultPath, false, "show_toast: missing 'text'");
        } else {
            pushToast(text);
            writeResult(resultPath, true, "toast queued");
        }
    } else if (action == "get_weapon") {
        // corroborated, but with a caveat: GTA V's equivalent native is
        // GET_CURRENT_PED_WEAPON(Ped, Hash*, BOOL), and this one has an
        // extra untyped int param wedged in the middle whose meaning isn't
        // known -- passed as 0 here. The out-param convention (pass the
        // address of a local, reinterpret_cast to Any) is confirmed from
        // Kerosene's own source, which uses it the same way for several
        // other out-param natives.
        Hash weaponHash = 0;
        const BOOL ok = WEAPON::GET_CURRENT_PED_WEAPON(player, reinterpret_cast<Any>(&weaponHash), 0, TRUE);
        if (!ok || weaponHash == 0) {
            writeResult(resultPath, false, "no weapon equipped (or unarmed)");
            return;
        }
        const std::string tmp = resultPath + ".tmp";
        FILE* f = fopen(tmp.c_str(), "wb");
        if (!f) {
            writeResult(resultPath, false, "couldn't write result file");
            return;
        }
        fprintf(f, "{\"ok\":true,\"weapon_hash\":%u}\n", static_cast<unsigned>(weaponHash));
        fclose(f);
        remove(resultPath.c_str());
        rename(tmp.c_str(), resultPath.c_str());
    } else if (action == "give_weapon") {
        std::string hashStr;
        if (!readField(json, "weapon_hash", hashStr)) {
            writeResult(resultPath, false, "give_weapon needs weapon_hash (captured earlier by get_weapon)");
            return;
        }
        // giveWeapon is ViceHook's own SDK helper (main.h), not a raw
        // native call -- it wraps whatever the game needs to add a weapon
        // to the player's inventory and have it ready to use.
        const bool ok = giveWeapon(player, static_cast<uint32_t>(strtoull(hashStr.c_str(), nullptr, 10)));
        writeResult(resultPath, ok, ok ? "weapon given" : "giveWeapon failed");
    } else if (action == "drive_to_coord") {
        // The game's own driver AI takes the player's current car to a
        // point, by road. auto_drive.h has the task itself and what it does
        // on the way; it keeps running after this returns, so the answer
        // means "on its way", not "arrived" (get_drive has the progress).
        std::string xs, ys, zs, speedStr, styleStr, rangeStr;
        if (!readField(json, "x", xs) || !readField(json, "y", ys)) {
            writeResult(resultPath, false, "drive_to_coord needs x, y");
            return;
        }
        Vector3 dest{};
        dest.x = static_cast<float>(atof(xs.c_str()));
        dest.y = static_cast<float>(atof(ys.c_str()));
        dest.z = readField(json, "z", zs) ? static_cast<float>(atof(zs.c_str())) : 0.0f;
        const float speed = readField(json, "speed", speedStr) ? static_cast<float>(atof(speedStr.c_str())) : autodrive::kDefaultSpeed;
        const int style = readField(json, "driving_style", styleStr) ? atoi(styleStr.c_str()) : autodrive::kStyleCalm;
        const float range = readField(json, "stop_range", rangeStr) ? static_cast<float>(atof(rangeStr.c_str())) : autodrive::kDefaultStopRange;
        std::string why;
        autowalk::end("driving instead");
        const bool ok = autodrive::start(player, dest, speed, style, range, why);
        writeResult(resultPath, ok, ok ? "driving there" : why);
    } else if (action == "drive_route") {
        // Through every point of "path" ("x,y,z x,y,z ...") without stopping
        // at any but the last; "loop" goes back to the first from there.
        std::string path, speedStr, styleStr, loopStr, why;
        std::vector<Vector3> route;
        if (readField(json, "path", path)) {
            for (const char* at = path.c_str(); *at;) {
                char* end = nullptr;
                float v[3] = {};
                int n = 0;
                for (; n < 3; ++n) {
                    v[n] = strtof(at, &end);
                    if (end == at || !std::isfinite(v[n])) break;
                    at = *end == ',' ? end + 1 : end;
                }
                if (n < 3) break;
                route.push_back(Vector3{v[0], v[1], v[2]});
            }
        }
        const float speed = readField(json, "speed", speedStr) ? static_cast<float>(atof(speedStr.c_str())) : autodrive::kDefaultSpeed;
        const int style = readField(json, "driving_style", styleStr) ? atoi(styleStr.c_str()) : autodrive::kStyleCalm;
        autowalk::end("driving instead");
        const bool ok = autodrive::startRoute(player, std::move(route), speed, style, readField(json, "loop", loopStr) && loopStr == "true", why);
        writeResult(resultPath, ok, ok ? "driving the route" : why);
    } else if (action == "drive_stop") {
        const bool was = autodrive::active();
        autodrive::end("stopped");
        writeResult(resultPath, true, was ? "stopped driving" : "wasn't driving");
    } else if (action == "get_drive") {
        writeDriveResult(resultPath, autodrive::active(), autodrive::remaining(), autodrive::g.last);
    } else if (action == "walk_to_coord") {
        // drive_to_coord on foot: the answer means "on the way".
        std::string xs, ys, speedStr, why;
        if (!readField(json, "x", xs) || !readField(json, "y", ys)) {
            writeResult(resultPath, false, "walk_to_coord needs x, y");
            return;
        }
        autodrive::end("walking instead");
        const Vector3 dest{static_cast<float>(atof(xs.c_str())), static_cast<float>(atof(ys.c_str())), 0.0f};
        const bool ok = autowalk::start(player, dest, readField(json, "speed", speedStr) ? static_cast<float>(atof(speedStr.c_str())) : 1.5f, why);
        writeResult(resultPath, ok, ok ? "walking there" : why);
    } else if (action == "walk_stop") {
        const bool was = autowalk::active();
        autowalk::end("stopped");
        writeResult(resultPath, true, was ? "stopped walking" : "wasn't walking");
    } else if (action == "get_walk") {
        writeDriveResult(resultPath, autowalk::active(), autowalk::remaining(), autowalk::g.last);
    } else if (action == "survey_ground") {
        // How high the ground is at x, y, and the highest thing standing
        // within "reach" metres along the line dx, dy: what a camera route
        // drawn on a map has to clear. Takes the player there to look.
        std::string xs, ys, dxs, dys, reachStr;
        if (!readField(json, "x", xs) || !readField(json, "y", ys)) {
            writeResult(resultPath, false, "survey_ground needs x, y");
            return;
        }
        if (freecam::active()) {
            writeResult(resultPath, false, "not while the camera is detached");
            return;
        }
        const float x = static_cast<float>(atof(xs.c_str())), y = static_cast<float>(atof(ys.c_str()));
        const float dx = readField(json, "dx", dxs) ? static_cast<float>(atof(dxs.c_str())) : 0.0f;
        const float dy = readField(json, "dy", dys) ? static_cast<float>(atof(dys.c_str())) : 0.0f;
        const float reach = std::min(readField(json, "reach", reachStr) ? static_cast<float>(atof(reachStr.c_str())) : 0.0f, 200.0f);
        autodrive::end("teleported away");
        autowalk::end("teleported away");
        const landing::Result there = landing::land(player, Vector3{x, y, 0.0f}, true, nullptr, false);
        if (!there.ok) {
            writeResult(resultPath, false, there.message);
            return;
        }
        float ground = 0.0f;
        const float z = !there.water && landing::groundAt(x, y, &ground) ? ground : there.at.z;
        float top = z;
        constexpr float kStep = 6.0f;
        for (float along = -reach; along <= reach; along += kStep) {
            float h = 0.0f;
            if (landing::groundAt(x + dx * along, y + dy * along, &h)) top = std::max(top, h);
        }
        writeSurveyResult(resultPath, z, top);
    } else if (action == "freecam_start") {
        fly::leave();  // a preview: flying goes on after it
        if (freecam::active()) {
            writeResult(resultPath, false, "freecam already active -- freecam_stop first");
            return;
        }
        // Without a pose it starts where the player is, looking their way.
        freecam::Pose from;
        if (!readPose(json, from)) {
            from.at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
            from.yaw = ENTITY::GET_ENTITY_HEADING(player) / freecam::kDegToRad;
        }
        std::string ease, why;
        const bool ok = freecam::start(player, from, readField(json, "ease", ease) ? static_cast<float>(atof(ease.c_str())) : freecam::kEase, why);
        writeResult(resultPath, ok, ok ? "freecam started" : why);
    } else if (action == "freecam_set") {
        if (!freecam::active()) {
            writeResult(resultPath, false, "freecam not active -- freecam_start first");
            return;
        }
        freecam::Pose to;
        if (!readPose(json, to)) {
            writeResult(resultPath, false, "freecam_set needs x, y, z, pitch, yaw");
            return;
        }
        // "ms" is how long to take getting there, "cut" to be there at once.
        // "smooth" flies through it like a drone, on to the "next_" pose.
        std::string ms, cut, smooth, nextMs;
        freecam::Pose next;
        const bool more = readPose(json, next, true) && readField(json, "next_ms", nextMs);
        freecam::go(to, readField(json, "ms", ms) ? strtoull(ms.c_str(), nullptr, 10) : 0, readField(json, "cut", cut) && cut == "true",
                    readField(json, "smooth", smooth) && smooth == "true", more ? &next : nullptr, strtoull(nextMs.c_str(), nullptr, 10));
        writeResult(resultPath, true, "target set");
    } else if (action == "freecam_stop") {
        const bool was_active = freecam::active();
        freecam::stop(player);
        writeResult(resultPath, true, was_active ? "freecam stopped" : "freecam already stopped");
    } else if (action == "set_invincible") {
        std::string onStr;
        const bool on = readField(json, "on", onStr) && onStr == "true";
        actions::setInvincible(player, on);
        writeResult(resultPath, true, on ? "god mode on" : "god mode off");
    } else {
        writeResult(resultPath, false, "unknown action: " + action);
    }
}

// Looking for a command file means asking the disk, which doesn't need doing
// every frame. By the clock, so a slow frame rate doesn't make commands late.
constexpr ULONGLONG kCommandCheckMs = 100;

// Two fibers. This one draws and steps whatever has to move every frame, so
// it never waits longer than a frame. Commands have their own (commandMain):
// landing after a teleport and giving a weapon both take many frames, and
// used to freeze the camera and blank the menu while they ran.
void uiMain() {
    hud::say = pushToast;
    keyboardHandlerRegister(hud::onKey);
    for (;;) {
        if (weather::tick()) {
            hud::m.weather = -1;
            pushToast("The game didn't take that weather");
        }
        hud::tick();
        drawToasts();  // over the menu
        fly::tick(hud::m.view != hud::View::Closed);
        freecam::tick();
        // Keys the menu has, or a preview presses, aren't the person steering.
        const bool inputOurs = freecam::active() || hud::m.view != hud::View::Closed || hudlink::g_state.playing;
        autodrive::tick(inputOurs);
        autowalk::tick(inputOurs);
        WAIT(0);
    }
}

void commandMain() {
    const std::string folder = ownFolder();
    const std::string commandPath = folder + "vicebench-command.json";
    const std::string resultPath = folder + "vicebench-result.json";
    const std::string ackPath = folder + "vicebench-ack.json";
    ULONGLONG nextCheck = 0;
    for (;;) {
        if (!hud::jobs.empty()) {
            const auto job = std::move(hud::jobs.front());
            hud::jobs.pop_front();
            job();
        }
        if (landing::watch()) pushToast("The ground there wouldn't hold you, so you're back where you were");
        if (const ULONGLONG now = GetTickCount64(); now >= nextCheck) {
            nextCheck = now + kCommandCheckMs;
            std::string json;
            if (readFile(commandPath, json)) {
                remove(commandPath.c_str());
                writeAck(ackPath);  // consumed -- stamp it before running, so a stuck command still has an ack
                runCommand(json, resultPath);
            }
        }
        WAIT(0);
    }
}
}  // namespace

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID reserved) {
    if (reason == DLL_PROCESS_ATTACH) {
        g_module = module;
        DisableThreadLibraryCalls(module);
        hudlink::g_folder = ownFolder() + "vicebench-hud\\";
        draw::g_folder = ownFolderUtf8() + "vicebench-hud\\";
        scriptRegister(module, uiMain);
        scriptRegister(module, commandMain);
    } else if (reason == DLL_PROCESS_DETACH) {
        if (reserved == nullptr) mouse::detach();
        // `reserved` is non-null when the whole process is terminating: DLL
        // unload order isn't guaranteed at that point, so calling back into
        // the game's natives is unsafe -- and moot anyway, since the process
        // (freecam's frozen ped included) is about to disappear with it.
        // `reserved` is null only for an explicit FreeLibrary-driven unload
        // with the game process still running (e.g. ViceHook reloading
        // plugins) -- the one case where a left-active freecam would
        // otherwise strand the player ped frozen, invisible and
        // non-collidable with no F10 handler left around to recover it.
        if (reserved == nullptr && freecam::active()) {
            freecam::stop(PLAYER::PLAYER_PED_ID());
        }
        // The game's drive and walk tasks outlive this plugin: hand over control.
        if (reserved == nullptr) autodrive::end("plugin unloaded");
        if (reserved == nullptr) autowalk::end("plugin unloaded");
        keyboardHandlerUnregister(hud::onKey);
        scriptUnregister(module);
    }
    return TRUE;
}
