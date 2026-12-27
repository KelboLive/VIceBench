// The scripted camera behind orbits and camera routes.
//
// Only the player's own ped is held still, hidden and made non-collidable
// while it flies. Everything else in the world carries on as normal, which is
// the point: that's what a benchmark wants to look at.
//
// The app sends a stop at a time, several hundred milliseconds or more apart,
// with how long the camera should take to get there. tick() moves an aim point
// along that way and has the camera follow it closely. Told what comes after
// that stop too, it flies like a drone: it passes a stop at the speed the way
// asks for, without a corner there, and speeds up and slows down gently at
// the ends. It never swings past a stop, so what the app measured to be clear
// stays clear. All of it goes by the clock, never by the
// frame: a benchmark's camera has to fly the same path at 30 fps as at 144.
//
// Creating the camera, its type, its units and streaming the world around it
// follow Kerosene's Detached Freecam (src/freecam.cpp, src/game.cpp, MIT
// License, Copyright (c) 2026 ACDevkit and the Kerosene contributors), which
// was checked in game.
#pragma once

#include "actions.h"
#include "main.h"
#include "natives.h"

#include <algorithm>
#include <cmath>

namespace freecam {

constexpr float kDegToRad = 0.01745329252f;
constexpr float kFov = 50.0f;

// How closely the camera follows its aim point: the share of the distance it
// closes in a sixtieth of a second. The app sends its own setting.
constexpr float kEase = 0.18f, kEaseMin = 0.02f, kEaseMax = 0.6f;

struct Pose {
    Vector3 at{};
    float pitch = 0.0f, yaw = 0.0f, roll = 0.0f;  // degrees; roll leans right
    Vector3 spot{};        // kept in the middle, whatever pitch and yaw say,
    bool watches = false;  // when it watches something
};

// How fast each part of a pose changes, a second.
struct Speed {
    float x = 0, y = 0, z = 0, pitch = 0, yaw = 0, roll = 0;
};

struct State {
    bool on = false;
    int cam = -1;
    float ease = kEase;
    Pose now, from, to;
    bool smooth = false;             // `leaves` and `passes` count
    Speed leaves, passes;            // at `from` and at `to`
    ULONGLONG since = 0, takes = 0;  // when the aim left `from`, and how long it has
    ULONGLONG last = 0;              // the last frame's time
};
inline State g;

inline bool active() { return g.on; }

// Where the player was left standing. The world loads around the camera, so the
// ground there may be gone when it ends: they're held until it's back.
struct Home {
    bool wanted = false;
    Vector3 at{};
    float heading = 0.0f;
};
inline Home g_home;

// ---- rotation units ---------------------------------------------------------
// GTA V's camera natives take degrees. Whether this build's do is settled the
// way Kerosene does it: the gameplay camera looks at the player, so whichever
// reading of its rotation points at them is the right one.
struct Units {
    int degrees = 0, radians = 0;
    int known = 0;  // 1 degrees, 2 radians
};
inline Units g_units;

inline Vector3 direction(const Vector3& rot, float toRad) {
    const float pitch = rot.x * toRad, yaw = rot.z * toRad;
    return Vector3{-std::sin(yaw) * std::cos(pitch), std::cos(yaw) * std::cos(pitch), std::sin(pitch)};
}

inline void learnUnits() {
    if (g_units.known || g.on || !CAM::IS_GAMEPLAY_CAM_RENDERING()) return;
    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!player.valid()) return;
    const Vector3 cam = CAM::GET_GAMEPLAY_CAM_COORD(), rot = CAM::GET_GAMEPLAY_CAM_ROT(2);
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
    Vector3 d{at.x - cam.x, at.y - cam.y, at.z + 0.4f - cam.z};
    const float length = std::sqrt(d.x * d.x + d.y * d.y + d.z * d.z);
    if (length < 0.1f) return;
    const auto along = [&](float toRad) {
        const Vector3 dir = direction(rot, toRad);
        return (dir.x * d.x + dir.y * d.y + dir.z * d.z) / length;
    };
    const float deg = along(kDegToRad), rad = along(1.0f);
    if (std::fabs(deg - rad) < 0.4f) return;  // this angle can't tell them apart
    if (deg > 0.8f && deg > rad) ++g_units.degrees;
    if (rad > 0.8f && rad > deg) ++g_units.radians;
    if (g_units.degrees >= 12 && g_units.degrees > g_units.radians * 4) g_units.known = 1;
    if (g_units.radians >= 12 && g_units.radians > g_units.degrees * 4) g_units.known = 2;
}

inline float toGame(float degrees) { return g_units.known == 2 ? degrees * kDegToRad : degrees; }

// ---- moving -----------------------------------------------------------------
// The short way round: 350 to 10 is 20 degrees, not 340.
inline float turn(float from, float to) { return std::remainder(to - from, 360.0f); }

inline Pose between(const Pose& a, const Pose& b, float t) {
    Pose out;
    out.at.x = a.at.x + (b.at.x - a.at.x) * t;
    out.at.y = a.at.y + (b.at.y - a.at.y) * t;
    out.at.z = a.at.z + (b.at.z - a.at.z) * t;
    out.pitch = a.pitch + (b.pitch - a.pitch) * t;
    out.yaw = a.yaw + turn(a.yaw, b.yaw) * t;
    out.roll = a.roll + (b.roll - a.roll) * t;
    out.watches = b.watches;
    out.spot = b.spot;
    return out;
}

constexpr float Speed::*kSpeeds[] = {&Speed::x, &Speed::y, &Speed::z, &Speed::pitch, &Speed::yaw, &Speed::roll};
constexpr int kParts = 6;
inline void parts(const Pose& p, float (&out)[kParts]) {
    out[0] = p.at.x, out[1] = p.at.y, out[2] = p.at.z, out[3] = p.pitch, out[4] = p.yaw, out[5] = p.roll;
}

// How fast to pass `at`, coming from `before` over `in` seconds and going on
// to `after` over `out`. Nothing that turns back or stands still there moves
// at all as it passes: that's what keeps it from swinging past (the slopes of
// Fritsch and Butland's monotone curve).
inline Speed passing(const Pose& before, const Pose& at, const Pose& after, float in, float out) {
    float a[kParts], b[kParts], c[kParts];
    parts(before, a), parts(at, b), parts(after, c);
    b[4] = a[4] + turn(a[4], b[4]);
    c[4] = b[4] + turn(b[4], c[4]);
    Speed s;
    if (in <= 0 || out <= 0) return s;
    for (int i = 0; i < kParts; ++i) {
        const float slope = (b[i] - a[i]) / in, next = (c[i] - b[i]) / out;
        if (slope * next <= 0) continue;
        const float w1 = 2 * out + in, w2 = out + 2 * in;
        s.*kSpeeds[i] = (w1 + w2) / (w1 / slope + w2 / next);
    }
    return s;
}

// Between the ends of a leg at the speeds they're passed with, and how fast
// it's going there.
inline Pose along(const Pose& a, const Pose& b, const Speed& leaves, const Speed& passes, float seconds, float t, Speed* going) {
    float from[kParts], to[kParts], out[kParts];
    parts(a, from), parts(b, to);
    to[4] = from[4] + turn(from[4], to[4]);
    const float t2 = t * t, t3 = t2 * t;
    for (int i = 0; i < kParts; ++i) {
        const float v0 = leaves.*kSpeeds[i] * seconds, v1 = passes.*kSpeeds[i] * seconds;
        out[i] = (2 * t3 - 3 * t2 + 1) * from[i] + (t3 - 2 * t2 + t) * v0 + (3 * t2 - 2 * t3) * to[i] + (t3 - t2) * v1;
        if (going)
            going->*kSpeeds[i] = ((6 * t2 - 6 * t) * from[i] + (3 * t2 - 4 * t + 1) * v0 + (6 * t - 6 * t2) * to[i] + (3 * t2 - 2 * t) * v1) / seconds;
    }
    Pose p = b;
    p.at = Vector3{out[0], out[1], out[2]};
    p.pitch = out[3], p.yaw = out[4], p.roll = out[5];
    return p;
}

inline void watch(Pose& p) {
    if (!p.watches) return;
    const float dx = p.spot.x - p.at.x, dy = p.spot.y - p.at.y, flat = std::hypot(dx, dy);
    p.pitch = std::clamp(std::atan2(p.spot.z - p.at.z, std::max(flat, 0.01f)) / kDegToRad, -85.0f, 85.0f);
    if (flat > 1.0f) p.yaw = std::atan2(-dx, dy) / kDegToRad;
}

inline Pose aim(ULONGLONG now, Speed* going = nullptr) {
    if (going) *going = g.passes;
    if (now - g.since >= g.takes) {
        if (!g.smooth) return g.to;
        // The next one is on its way: don't stop and wait for it.
        const float late = static_cast<float>(std::min<ULONGLONG>(now - g.since - g.takes, 250)) / 1000.0f;
        Pose on = g.to;
        on.at.x += g.passes.x * late, on.at.y += g.passes.y * late, on.at.z += g.passes.z * late;
        on.pitch += g.passes.pitch * late, on.yaw += g.passes.yaw * late, on.roll += g.passes.roll * late;
        return on;
    }
    if (g.smooth) {
        const float seconds = static_cast<float>(g.takes) / 1000.0f;
        return along(g.from, g.to, g.leaves, g.passes, seconds, static_cast<float>(now - g.since) / static_cast<float>(g.takes), going);
    }
    return between(g.from, g.to, static_cast<float>(now - g.since) / static_cast<float>(g.takes));
}

inline void apply() {
    CAM::SET_CAM_COORD(g.cam, g.now.at, FALSE);
    CAM::SET_CAM_ROT(g.cam, Vector3{toGame(g.now.pitch), toGame(g.now.roll), toGame(g.now.yaw)}, 2, FALSE);
}

// Sends the camera to `to`, `ms` from now. `cut` puts it there at once.
// `smooth` flies there like a drone: on to `next` over `nextMs` when there is
// one, coming to rest when there isn't.
inline void go(const Pose& to, ULONGLONG ms, bool cut, bool smooth = false, const Pose* next = nullptr, ULONGLONG nextMs = 0) {
    const ULONGLONG now = GetTickCount64();
    Speed going;
    const Pose was = aim(now, &going);
    g.leaves = g.smooth && !cut ? going : Speed{};
    g.smooth = smooth && !cut && ms > 0;
    g.passes = Speed{};
    if (g.smooth && next) g.passes = passing(was, to, *next, static_cast<float>(ms) / 1000.0f, static_cast<float>(nextMs) / 1000.0f);
    g.from = cut ? to : was;
    g.to = to;
    g.since = now;
    g.takes = cut ? 0 : ms;
    if (cut) g.now = to, watch(g.now);
}

// Back on their feet after a flight. Waits, so only on the command fiber.
inline void bringHome() {
    if (!g_home.wanted || g.on) return;
    g_home.wanted = false;
    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!player.valid()) return;
    // At the wheel they're wherever the vehicle is.
    if (!landing::usable(player) || PED::IS_PED_IN_ANY_VEHICLE(player, FALSE, FALSE, FALSE)) return landing::release(player, false);
    Vector3 at = g_home.at;
    const float heading = g_home.heading;
    landing::holdUntilLoaded(player, at, &heading, landing::kExactMinMs, landing::kExactMaxMs);
    if (g.on) return;  // off again: that one brings them back
    // They may have been in the air when it began.
    float ground = 0.0f, water = 0.0f;
    if (landing::groundAt(at.x, at.y, &ground) && ground < at.z - 2.5f)
        at.z = (landing::waterAt(at.x, at.y, ground, &water) ? water : ground) + 1.0f;
    landing::place(player, at);
    landing::release(player, false);
    landing::startWatch(player, at, at.z - 8.0f, at, heading, false);
}

// `letGo`: right away, when nothing of the plugin runs after this.
inline void stop(const Entity& player, bool letGo = false) {
    if (!g.on) return;
    CAM::SET_CAM_ACTIVE(g.cam, FALSE);
    CAM::RENDER_SCRIPT_CAMS(FALSE, FALSE, 0, TRUE, FALSE, 0);
    CAM::DESTROY_CAM(g.cam, FALSE);
    STREAMING::CLEAR_FOCUS();
    g.on = false;
    g.cam = -1;
    if (!player.valid()) return;
    if (letGo) ENTITY::FREEZE_ENTITY_POSITION(player, FALSE);
    else g_home.wanted = true;
    ENTITY::SET_ENTITY_VISIBLE(player, TRUE);
    ENTITY::SET_ENTITY_COLLISION(player, TRUE, TRUE, FALSE);
    actions::restoreInvincible(player);  // whatever the scene had set
}

// False with the reason in `why` when the game makes no camera.
inline bool start(const Entity& player, const Pose& from, float ease, std::string& why) {
    // 0 is a camera like any other; only a negative handle is a failure.
    const int cam = CAM::CREATE_CAMERA(actions::hashOf("DEFAULT_SCRIPTED_CAMERA"), FALSE);
    if (cam < 0) {
        why = "the game didn't make a camera";
        return false;
    }
    g = State{};
    g.cam = cam;
    g.ease = std::clamp(ease, kEaseMin, kEaseMax);
    go(from, 0, true);
    g.last = g.since;
    apply();
    CAM::SET_CAM_FOV(cam, kFov);
    CAM::SET_CAM_ACTIVE(cam, TRUE);
    CAM::RENDER_SCRIPT_CAMS(TRUE, FALSE, 0, TRUE, FALSE, 0);
    // One flight right after another: they haven't been brought back yet.
    if (!g_home.wanted) g_home = Home{false, ENTITY::GET_ENTITY_COORDS(player, FALSE), ENTITY::GET_ENTITY_HEADING(player)};
    g_home.wanted = false;
    ENTITY::FREEZE_ENTITY_POSITION(player, TRUE);
    ENTITY::SET_ENTITY_VISIBLE(player, FALSE);
    ENTITY::SET_ENTITY_COLLISION(player, FALSE, FALSE, FALSE);
    ENTITY::SET_ENTITY_INVINCIBLE(player, TRUE);
    g.on = true;
    return true;
}

// Every frame, on the drawing fiber.
inline void tick() {
    learnUnits();
    if (!g.on) return;
    // The way out that needs nothing else to be working: the app could have
    // crashed, and the player is frozen and invisible.
    if (GetAsyncKeyState(VK_F10) & 0x8000) return stop(PLAYER::PLAYER_PED_ID());
    const ULONGLONG now = GetTickCount64();
    const float frames = static_cast<float>(now - g.last) * 0.06f;  // in sixtieths of a second
    g.last = now;
    g.now = between(g.now, aim(now), 1.0f - std::pow(1.0f - g.ease, frames));
    watch(g.now);
    apply();
    // Load the world around the camera, not around the player it left behind.
    STREAMING::SET_FOCUS_POS_AND_VEL(g.now.at, Vector3{});
}

}  // namespace freecam
