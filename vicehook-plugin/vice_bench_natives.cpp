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

// GetAsyncKeyState (used by tickFreecam's F10 failsafe below) lives in
// user32.lib, which build.bat's link line doesn't add by default (it only
// links ViceHook.lib) -- pulled in here instead of touching the build
// script, so the link step doesn't need a separate /link user32.lib flag.
#pragma comment(lib, "user32.lib")

namespace {
HMODULE g_module = nullptr;
bool g_overlayOn = false;  // off by default -- vicebench turns it on only while its own capture UI is open

// Freecam: a scripted camera (CAM::*) that replaces the rendered viewpoint
// without touching the simulation at all -- unlike teleport/set_wanted_level
// above, nothing here freezes the world, the AI scheduler, or physics. Only
// the player's own ped is frozen/hidden/made non-collidable for the duration,
// the same way every GTA V noclip/spectate trainer mode does it, so it can't
// wander into traffic or take damage while the camera is pointed elsewhere --
// every other ped and vehicle keeps simulating exactly as in normal play.
//
// vicebench sends `freecam_set` at its own command-polling cadence (see
// kCommandCheckFrames below -- about 4/second), far too coarse to move a
// camera smoothly on its own. Rather than poll faster (more disk I/O for
// every command, not just this one), each `freecam_set` is treated as a new
// *target* pose, and every rendered frame -- regardless of the command-check
// cadence -- eases the cam a fraction of the way from wherever it actually is
// toward that target (see `tickFreecam` below). The result is continuous
// motion from sparse setpoints, the same tradeoff `input_macro/drive.rs`
// documents for its own ~4 Hz position feedback.
// A cam handle is a plain `int` in this SDK -- there is no `Camera` type
// (confirmed against the pinned natives.h: CREATE_CAMERA/CREATE_CAMERA_WITH_PARAMS
// return int, DESTROY_CAM/SET_CAM_ACTIVE/SET_CAM_COORD/SET_CAM_ROT all take one).
int g_freecamHandle = 0;
bool g_freecamActive = false;
Vector3 g_freecamPos{};  // the cam's actual current (eased) position
Vector3 g_freecamRot{};  // the cam's actual current (eased) rotation (x=pitch, z=yaw, y=roll, degrees)
Vector3 g_freecamTargetPos{};
Vector3 g_freecamTargetRot{};
// Eased this fraction of the remaining distance per frame, not a fixed speed
// -- stays smooth whether the next setpoint is near or far, and never
// overshoots. This was originally a fixed, untuned guess; it's now runtime-
// configurable (see g_freecamEaseAmount below) so vicebench can tune it from
// App Settings or per saved scene without a plugin rebuild. The constant
// remains as the fallback whenever a flythrough is started with no explicit
// value -- keeps old behavior for anyone who never touches the new setting.
constexpr float kFreecamEasePerFrame = 0.18f;

// The ease amount actually in effect for the current (or next) flythrough.
// Set from `freecam_start`'s optional "ease" field; reset to the constant
// default whenever that field is absent, so a flythrough started without it
// behaves exactly as every flythrough always has. Clamped to a conservative
// range on the way in (see freecam_start's handling below) -- 0 would freeze
// the camera in place forever, and anything much above ~0.6 starts visibly
// stepping between setpoints rather than easing.
constexpr float kFreecamEaseMin = 0.02f;
constexpr float kFreecamEaseMax = 0.6f;
float g_freecamEaseAmount = kFreecamEasePerFrame;

float easeTowards(float current, float target, float amount) {
    return current + (target - current) * amount;
}

// Yaw (and any other heading in degrees) wraps at 360 -- naive subtraction
// across the seam (e.g. current=350, target=10) gives a delta of -340 and
// spins the camera the long way around instead of the short 20-degree turn.
// Folds the raw delta into (-180, 180] first so easeTowards always eases
// along the short arc, whichever side of 0/360 the two angles fall on.
float shortestAngleDelta(float current, float target) {
    float delta = std::fmod(target - current, 360.0f);
    if (delta > 180.0f) {
        delta -= 360.0f;
    } else if (delta < -180.0f) {
        delta += 360.0f;
    }
    return delta;
}

float easeTowardsAngle(float current, float target, float amount) {
    return current + shortestAngleDelta(current, target) * amount;
}

// Shared by the ordinary `freecam_stop` command and the F10 failsafe below --
// restores the player ped and hands the camera back to the game exactly the
// same way either path is reached.
void stopFreecam(const Entity& player) {
    if (!g_freecamActive) return;
    // RENDER_SCRIPT_CAMS takes 6 args here (confirmed against natives.h: BOOL,
    // BOOL, int, BOOL, BOOL, int) -- one more than the classic 5-arg public
    // reference this was first written against. The trailing int (p5) has no
    // confirmed meaning; 0 is a guess. The native's own label is unchanged --
    // only this one new param is unverified, not the whole call.
    CAM::RENDER_SCRIPT_CAMS(FALSE, FALSE, 0, TRUE, FALSE, 0);  // verified-medium
    CAM::DESTROY_CAM(g_freecamHandle, FALSE);                  // verified-medium
    g_freecamHandle = 0;
    g_freecamActive = false;
    if (player.valid()) {
        ENTITY::FREEZE_ENTITY_POSITION(player, FALSE);
        ENTITY::SET_ENTITY_VISIBLE(player, TRUE);       // corroborated -- 2 args, not 3
        // SET_ENTITY_COLLISION takes 4 args here (Entity, BOOL, BOOL, BOOL),
        // not the 2-arg form this was first written against. p1 is the
        // on/off toggle this call already relied on; p2/p3 have no confirmed
        // meaning, so both are set to the same value as p1 as the least
        // surprising guess (full restore vs. full disable), not a confirmed
        // per-flag meaning.
        ENTITY::SET_ENTITY_COLLISION(player, TRUE, TRUE, TRUE);  // corroborated
        ENTITY::SET_ENTITY_INVINCIBLE(player, FALSE);            // verified-medium
        // No SET_PLAYER_CONTROL in this SDK (and no equivalent helper in
        // main.h) -- see the matching comment in freecam_start below for why
        // frozen + visible + collidable + damageable is sufficient without
        // it once freecam ends.
    }
}

// In-game toasts: short-lived on-screen lines (vicebench's own toast system
// only reaches the app window, which the player usually isn't looking at
// while flying a freecam route) -- added via the `show_toast` command below
// so vicebench can confirm things like "waypoint 3 added" without the player
// alt-tabbing to check. Drawn every frame regardless of g_overlayOn (the
// position readout is opt-in diagnostics; these are pass/fail feedback for an
// action the player just took, so they always show). GetTickCount64 (not a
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
            draw::picture("toast", draw::g_wide / 2 - 320, y - 28, 640, 56);
            draw::text(draw::fit(toast.first, 580, 18), draw::g_wide / 2, y, 18, draw::kWhite, draw::Weight::Medium, draw::kCentre);
        } else {
            // The app hasn't put the HUD's pictures here: plain text.
            drawText(toast.first.c_str(), 0.5f, y / draw::kHigh, 0.022f, 0xFFFFFFFFu, 1);
        }
        y += 64;
    }
}

// Called every frame freecam is active, independent of the command-check
// cadence -- see the block comment above. Applies the eased pose to the cam
// each frame regardless of whether a new command arrived that frame, and
// checks the F10 failsafe: freecam freezes/hides/decollides the player ped
// for as long as it's active, so if vicebench (or the command file
// round-trip) ever hangs or crashes mid-session, the person needs a way
// back into their own ped that doesn't depend on vicebench at all. F10 is
// checked here (every frame, Win32 GetAsyncKeyState, no native/game
// involvement) rather than through the command-file protocol for exactly
// that reason -- it works even if vicebench's own process is gone.
void tickFreecam() {
    if (!g_freecamActive) return;
    if (GetAsyncKeyState(VK_F10) & 0x8000) {
        stopFreecam(PLAYER::PLAYER_PED_ID());
        return;
    }
    g_freecamPos.x = easeTowards(g_freecamPos.x, g_freecamTargetPos.x, g_freecamEaseAmount);
    g_freecamPos.y = easeTowards(g_freecamPos.y, g_freecamTargetPos.y, g_freecamEaseAmount);
    g_freecamPos.z = easeTowards(g_freecamPos.z, g_freecamTargetPos.z, g_freecamEaseAmount);
    // Pitch (x) is always clamped well inside +/-90 by the capture side, so
    // it never nears the 0/360 seam -- plain easeTowards is fine there. Yaw
    // (z) is a full 0-360 heading and does cross that seam routinely, so it
    // needs the shortest-arc version. Roll (y) is unused by this plugin
    // (freecam never tilts the horizon -- see CamPose's own doc comment) but
    // is still a heading in principle, so it gets the safe version too.
    g_freecamRot.x = easeTowards(g_freecamRot.x, g_freecamTargetRot.x, g_freecamEaseAmount);
    g_freecamRot.y = easeTowardsAngle(g_freecamRot.y, g_freecamTargetRot.y, g_freecamEaseAmount);
    g_freecamRot.z = easeTowardsAngle(g_freecamRot.z, g_freecamTargetRot.z, g_freecamEaseAmount);
    // Both take one more arg here than this was first written against
    // (confirmed against natives.h): SET_CAM_COORD's trailing BOOL and
    // SET_CAM_ROT's trailing BOOL (after the existing rotation-order int)
    // have no confirmed meaning -- FALSE is a guess for both, not a
    // confirmed "don't do this" flag. Native-level labels unchanged.
    CAM::SET_CAM_COORD(g_freecamHandle, g_freecamPos, FALSE);  // verified-medium (mirrors teleport's SET_ENTITY_COORDS confidence)
    CAM::SET_CAM_ROT(g_freecamHandle, g_freecamRot, 2, FALSE); // guide confidence: the rotation-order int (2) is a common default, unconfirmed here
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

void writePositionResult(const std::string& path, float x, float y, float z, float heading) {
    const std::string tmp = path + ".tmp";
    FILE* f = fopen(tmp.c_str(), "wb");
    if (!f) return;
    fprintf(f, "{\"ok\":true,\"x\":%.3f,\"y\":%.3f,\"z\":%.3f,\"heading\":%.5f}\n", x, y, z, heading);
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
    // freecam_stop must keep working even with no valid player ped (an edge
    // case stopFreecam() itself guards for) -- otherwise a lost ped would
    // leave the scripted camera rendering forever with no way to clear it
    // through the command protocol (the F10 failsafe still would, since it
    // doesn't gate on the ped at all).
    const bool pedFree =
        (action == "set_weather" || action == "set_overlay" || action == "freecam_stop" || action == "show_toast" ||
         action == "drive_stop" || action == "get_drive");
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
        // Never a jump under a flying camera's frozen ped into a vehicle.
        const Entity vehicle = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
        const Entity& mover = seekGround && !g_freecamActive && vehicle.valid() ? vehicle : player;
        const landing::Result landed = landing::land(mover, pos, seekGround, hasHeading ? &heading : nullptr, g_freecamActive);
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
        const bool ok = autodrive::start(player, dest, speed, style, range, why);
        writeResult(resultPath, ok, ok ? "driving there" : why);
    } else if (action == "drive_stop") {
        const bool was = autodrive::active();
        autodrive::end("stopped");
        writeResult(resultPath, true, was ? "stopped driving" : "wasn't driving");
    } else if (action == "get_drive") {
        writeDriveResult(resultPath, autodrive::active(), autodrive::remaining(), autodrive::g.last);
    } else if (action == "freecam_start") {
        if (g_freecamActive) {
            writeResult(resultPath, false, "freecam already active -- freecam_stop first");
            return;
        }
        // Optional explicit start pose (an authored flythrough's first
        // keyframe); falls back to the player's current position/heading so
        // the common case -- "detach the camera right where I'm standing" --
        // needs no fields at all.
        std::string xs, ys, zs, pitchs, yaws;
        Vector3 pos{};
        Vector3 rot{};
        if (readField(json, "x", xs) && readField(json, "y", ys) && readField(json, "z", zs)) {
            pos.x = static_cast<float>(atof(xs.c_str()));
            pos.y = static_cast<float>(atof(ys.c_str()));
            pos.z = static_cast<float>(atof(zs.c_str()));
        } else {
            pos = ENTITY::GET_ENTITY_COORDS(player, FALSE);  // verified-medium, same call as get_position
        }
        rot.x = readField(json, "pitch", pitchs) ? static_cast<float>(atof(pitchs.c_str())) : 0.0f;
        rot.z = readField(json, "yaw", yaws) ? static_cast<float>(atof(yaws.c_str())) : ENTITY::GET_ENTITY_HEADING(player);
        rot.y = 0.0f;  // roll -- freecam never rolls the horizon, keeps orientation simple to author and to fly

        // Optional per-flythrough ease override (vicebench's global or
        // per-scene setting) -- reset to the built-in default whenever this
        // flythrough didn't send one, so a start with no "ease" field always
        // behaves exactly like every flythrough before this existed.
        std::string eases;
        if (readField(json, "ease", eases)) {
            const float parsed = static_cast<float>(atof(eases.c_str()));
            g_freecamEaseAmount = std::clamp(parsed, kFreecamEaseMin, kFreecamEaseMax);
        } else {
            g_freecamEaseAmount = kFreecamEasePerFrame;
        }

        // CREATE_CAMERA_WITH_PARAMS (confirmed against natives.h; the plugin
        // was first written against a 5-arg public reference under the name
        // CREATE_CAM_WITH_PARAMS, which doesn't exist in this SDK) takes a
        // Hash for the cam name, not a raw string -- hashed the same way
        // set_weather's `name` field is above. "DEFAULT_SCRIPTED_CAMERA" as
        // the name itself is still an inferred-medium guess (conventional in
        // every public reference, not confirmed against this game's own
        // camera-name registry); only the native's existence and arg count
        // were confirmed against the pinned SDK header.
        const Hash camNameHash = MISC::GET_HASH_KEY(reinterpret_cast<Any>("DEFAULT_SCRIPTED_CAMERA"));
        g_freecamHandle = CAM::CREATE_CAMERA_WITH_PARAMS(camNameHash, pos, rot, 50.0f, TRUE, 0);
        if (g_freecamHandle == 0) {
            writeResult(resultPath, false, "CREATE_CAMERA_WITH_PARAMS failed");
            return;
        }
        g_freecamPos = pos;
        g_freecamRot = rot;
        g_freecamTargetPos = pos;
        g_freecamTargetRot = rot;
        CAM::SET_CAM_ACTIVE(g_freecamHandle, TRUE);            // verified-medium
        // RENDER_SCRIPT_CAMS's trailing int (p5) has no confirmed meaning --
        // see the matching call (and its fuller comment) in stopFreecam above.
        CAM::RENDER_SCRIPT_CAMS(TRUE, FALSE, 0, TRUE, FALSE, 0);  // verified-medium
        // The player ped stays exactly where it was, out of frame, inert:
        // frozen (won't fall/walk), invisible and non-collidable (can't be
        // seen or hit). None of this touches any OTHER entity -- every other
        // ped/vehicle keeps simulating untouched.
        //
        // There is deliberately no "disable player control" call here: this
        // SDK has no SET_PLAYER_CONTROL (confirmed against natives.h's PLAYER
        // namespace), and main.h offers no equivalent helper either. The
        // nearest real native, PAD::DISABLE_CONTROL_ACTION, disables one
        // control at a time and needs calling every frame per control id --
        // a materially different (and much larger) change, not a drop-in
        // substitute, so it isn't used here. Freezing position already makes
        // movement input a no-op on the ped; invisible + non-collidable means
        // there's nothing to see or hit even if an input did reach it. The
        // one gap this leaves: a weapon-fire or action key bound to the
        // ped could still fire while freecam is active, since input itself
        // isn't disabled -- acceptable for a camera-only feature, but worth
        // knowing before trusting a flythrough recorded near something that
        // reacts to being shot at.
        ENTITY::FREEZE_ENTITY_POSITION(player, TRUE);          // verified-medium
        ENTITY::SET_ENTITY_VISIBLE(player, FALSE);             // corroborated -- 2 args, not 3
        // SET_ENTITY_COLLISION takes 4 args here -- see stopFreecam's
        // matching call for the same p2/p3 guess (mirrors p1).
        ENTITY::SET_ENTITY_COLLISION(player, FALSE, FALSE, FALSE);  // corroborated
        ENTITY::SET_ENTITY_INVINCIBLE(player, TRUE);                // verified-medium, same native set_invincible uses
        g_freecamActive = true;
        writeResult(resultPath, true, "freecam started");
    } else if (action == "freecam_set") {
        if (!g_freecamActive) {
            writeResult(resultPath, false, "freecam not active -- freecam_start first");
            return;
        }
        std::string xs, ys, zs, pitchs, yaws;
        if (!readField(json, "x", xs) || !readField(json, "y", ys) || !readField(json, "z", zs) ||
            !readField(json, "pitch", pitchs) || !readField(json, "yaw", yaws)) {
            writeResult(resultPath, false, "freecam_set needs x, y, z, pitch, yaw");
            return;
        }
        g_freecamTargetPos.x = static_cast<float>(atof(xs.c_str()));
        g_freecamTargetPos.y = static_cast<float>(atof(ys.c_str()));
        g_freecamTargetPos.z = static_cast<float>(atof(zs.c_str()));
        g_freecamTargetRot.x = static_cast<float>(atof(pitchs.c_str()));
        g_freecamTargetRot.z = static_cast<float>(atof(yaws.c_str()));
        g_freecamTargetRot.y = 0.0f;
        // tickFreecam() (called every frame from uiMain) eases toward this
        // target -- nothing else to do here but record it.
        writeResult(resultPath, true, "target set");
    } else if (action == "freecam_stop") {
        const bool was_active = g_freecamActive;
        stopFreecam(player);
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

// Two fibers. This one draws and steps whatever has to move every frame, so
// it never waits longer than a frame. Commands have their own (commandMain):
// landing after a teleport and giving a weapon both take many frames, and
// used to freeze the camera and blank the overlay while they ran.
void uiMain() {
    hud::say = pushToast;
    keyboardHandlerRegister(hud::onKey);
    for (;;) {
        drawOverlay();
        hud::tick();
        drawToasts();  // over the menu
        tickFreecam();  // every frame, not gated by kCommandCheckFrames -- see the block comment above g_freecamHandle
        // Keys the menu has, or a preview presses, aren't the person steering.
        autodrive::tick(g_freecamActive || hud::m.view != hud::View::Closed || hudlink::g_state.playing);
        WAIT(0);
    }
}

void commandMain() {
    const std::string folder = ownFolder();
    const std::string commandPath = folder + "vicebench-command.json";
    const std::string resultPath = folder + "vicebench-result.json";
    const std::string ackPath = folder + "vicebench-ack.json";
    int framesSinceCheck = 0;
    for (;;) {
        if (!hud::jobs.empty()) {
            const auto job = std::move(hud::jobs.front());
            hud::jobs.pop_front();
            job();
        }
        if (landing::watch()) pushToast("The ground there wouldn't hold you, so you're back where you were");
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
    if (reason == DLL_PROCESS_ATTACH) {
        g_module = module;
        DisableThreadLibraryCalls(module);
        hudlink::g_folder = ownFolder() + "vicebench-hud\\";
        draw::g_folder = ownFolderUtf8() + "vicebench-hud\\";
        scriptRegister(module, uiMain);
        scriptRegister(module, commandMain);
    } else if (reason == DLL_PROCESS_DETACH) {
        // `reserved` is non-null when the whole process is terminating: DLL
        // unload order isn't guaranteed at that point, so calling back into
        // the game's natives is unsafe -- and moot anyway, since the process
        // (freecam's frozen ped included) is about to disappear with it.
        // `reserved` is null only for an explicit FreeLibrary-driven unload
        // with the game process still running (e.g. ViceHook reloading
        // plugins) -- the one case where a left-active freecam would
        // otherwise strand the player ped frozen, invisible and
        // non-collidable with no F10 handler left around to recover it.
        if (reserved == nullptr && g_freecamActive) {
            stopFreecam(PLAYER::PLAYER_PED_ID());
        }
        // The game's drive task outlives this plugin: hand the wheel back.
        if (reserved == nullptr) autodrive::end("plugin unloaded");
        keyboardHandlerUnregister(hud::onKey);
        scriptUnregister(module);
    }
    return TRUE;
}
