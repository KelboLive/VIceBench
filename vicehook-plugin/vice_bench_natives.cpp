// ViceBench Natives: a minimal standalone ViceHook plugin (NOT a Kerosene
// addon -- it works with or without Kerosene installed) that drives the game's
// own script natives directly: teleport, weather, wanted level, god mode and
// re-equipping a previously captured weapon. This is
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

#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <string>

namespace {
HMODULE g_module = nullptr;
bool g_overlayOn = false;  // off by default -- vicebench turns it on only while its own capture UI is open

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

void writePositionResult(const std::string& path, float x, float y, float z, float heading) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"ok\":true,\"x\":%.3f,\"y\":%.3f,\"z\":%.3f,\"heading\":%.5f}\n", x, y, z, heading);
    fclose(f);
    remove(path.c_str());
    rename(tmp.c_str(), path.c_str());
}

void runCommand(const std::string& json, const std::string& resultPath) {
    std::string action;
    if (!readField(json, "action", action)) {
        writeResult(resultPath, false, "no action field");
        return;
    }

    // Most actions drive the player ped, so they need one to exist. The two
    // that don't (set_weather, set_overlay) must keep working during a loading
    // screen or before the ped spawns, so the validity gate is per-action
    // rather than a global early-return -- a global gate would silently fail
    // those ped-free commands whenever no ped is up yet.
    const bool pedFree = (action == "set_weather" || action == "set_overlay");
    const Entity player = PLAYER::PLAYER_PED_ID();  // verified-medium
    if (!pedFree && !player.valid()) {
        writeResult(resultPath, false, "no player ped yet");
        return;
    }

    if (action == "teleport") {
        std::string xs, ys, zs, hs;
        if (!readField(json, "x", xs) || !readField(json, "y", ys) || !readField(json, "z", zs)) {
            writeResult(resultPath, false, "teleport needs x, y, z");
            return;
        }
        Vector3 pos{};
        pos.x = static_cast<float>(atof(xs.c_str()));
        pos.y = static_cast<float>(atof(ys.c_str()));
        pos.z = static_cast<float>(atof(zs.c_str()));
        if (readField(json, "heading", hs)) {
            // guide confidence (unchecked third-party name): the trailing
            // bool/float params beyond entity+position+heading are a best
            // guess modeled on SET_ENTITY_COORDS below, not confirmed.
            ENTITY::_SET_ENTITY_COORDS_AND_HEADING(player, pos, static_cast<float>(atof(hs.c_str())), FALSE, FALSE, TRUE);
        } else {
            // verified-medium for entity+position; the 4 bool params and
            // trailing float are an unconfirmed best guess (GTA V's
            // equivalent native takes 3 per-axis bools + a "clear area"
            // bool and nothing else, so the game's extra float param here is
            // new and its meaning isn't known yet -- test before relying
            // on it for anything precise).
            ENTITY::SET_ENTITY_COORDS(player, pos, FALSE, FALSE, FALSE, TRUE, 0.0f);
        }
        writeResult(resultPath, true, "teleported");
    } else if (action == "set_weather") {
        std::string name, frozenStr;
        if (!readField(json, "name", name)) {
            writeResult(resultPath, false, "set_weather needs name (a weather type id from weather_types.inc, e.g. am_clear)");
            return;
        }
        // inferred-medium: GET_HASH_KEY, called the standard way (the
        // string's own pointer as the argument cell).
        const Hash h = MISC::GET_HASH_KEY(reinterpret_cast<Any>(name.c_str()));
        MISC::SET_WEATHER_TYPE(h, FALSE, FALSE, FALSE, 0.0f, FALSE, FALSE);  // verified-high
        if (readField(json, "frozen", frozenStr) && frozenStr == "true") {
            MISC::_SET_WEATHER_TYPE_FROZEN(TRUE);  // guide confidence: unchecked
        }
        writeResult(resultPath, true, "weather set");
    } else if (action == "clear_wanted_level") {
        PLAYER::CLEAR_PLAYER_WANTED_LEVEL(player);  // verified-medium
        writeResult(resultPath, true, "wanted level cleared");
    } else if (action == "set_wanted_level") {
        std::string levelStr;
        if (!readField(json, "level", levelStr)) {
            writeResult(resultPath, false, "set_wanted_level needs level");
            return;
        }
        PLAYER::CLEAR_PLAYER_WANTED_LEVEL(player);               // verified-medium
        PLAYER::VI_RAISE_PLAYER_WANTED_LEVEL(player, atoi(levelStr.c_str()));  // inferred-medium
        writeResult(resultPath, true, "wanted level set");
    } else if (action == "get_position") {
        // verified-medium / corroborated. The BOOL on GET_ENTITY_COORDS isn't
        // a confirmed meaning either -- FALSE is a guess, same caveat as
        // SET_ENTITY_COORDS's extra params above.
        const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
        const float heading = ENTITY::GET_ENTITY_HEADING(player);
        writePositionResult(resultPath, at.x, at.y, at.z, heading);
    } else if (action == "set_overlay") {
        std::string onStr;
        g_overlayOn = readField(json, "on", onStr) && onStr == "true";
        writeResult(resultPath, true, g_overlayOn ? "overlay on" : "overlay off");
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
    } else if (action == "set_invincible") {
        std::string onStr;
        const bool on = readField(json, "on", onStr) && onStr == "true";
        ENTITY::SET_ENTITY_INVINCIBLE(player, on ? TRUE : FALSE);          // verified-medium
        ENTITY::SET_ENTITY_CAN_BE_DAMAGED(player, on ? FALSE : TRUE);      // corroborated
        writeResult(resultPath, true, on ? "god mode on" : "god mode off");
    } else {
        writeResult(resultPath, false, "unknown action: " + action);
    }
}

// The overlay only persists while drawn every frame (ViceHook clears its
// draw list each frame), so this runs on a tight WAIT(0) loop; checking for
// a command file is comparatively expensive (disk I/O) and doesn't need
// that cadence, so it only happens every kCommandCheckFrames iterations.
constexpr int kCommandCheckFrames = 15;  // roughly 4x/second at 60 fps

void drawOverlay() {
    if (!g_overlayOn) return;
    const Entity player = PLAYER::PLAYER_PED_ID();
    char line[128];
    if (player.valid()) {
        const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
        const float heading = ENTITY::GET_ENTITY_HEADING(player);
        snprintf(line, sizeof line, "x %.1f  y %.1f  z %.1f  heading %.3f", at.x, at.y, at.z, heading);
    } else {
        snprintf(line, sizeof line, "No player ped yet");
    }
    drawText(line, 0.01f, 0.01f, 0.018f, 0xFFFFFFFFu, 0);
}

void uiMain() {
    const std::string folder = ownFolder();
    const std::string commandPath = folder + "vicebench-command.json";
    const std::string resultPath = folder + "vicebench-result.json";
    const std::string ackPath = folder + "vicebench-ack.json";
    int framesSinceCheck = 0;
    for (;;) {
        drawOverlay();
        if (++framesSinceCheck >= kCommandCheckFrames) {
            framesSinceCheck = 0;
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
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        g_module = module;
        DisableThreadLibraryCalls(module);
        scriptRegister(module, uiMain);
    } else if (reason == DLL_PROCESS_DETACH) {
        scriptUnregister(module);
    }
    return TRUE;
}
