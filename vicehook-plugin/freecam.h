// The scripted camera behind orbits and camera routes.
//
// Only the player's own ped is held still, hidden and made non-collidable
// while it flies. Everything else in the world carries on as normal, which is
// the point: that's what a benchmark wants to look at.
//
// The app sends a stop at a time, several hundred milliseconds or more apart,
// with how long the camera should take to get there. tick() moves an aim point
// along that line at an even speed and has the camera follow it closely, which
// rounds off the corners between stops. Both go by the clock, never by the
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
    float pitch = 0.0f, yaw = 0.0f;  // degrees
};

struct State {
    bool on = false;
    int cam = -1;
    float ease = kEase;
    Pose now, from, to;
    ULONGLONG since = 0, takes = 0;  // when the aim left `from`, and how long it has
    ULONGLONG last = 0;              // the last frame's time
};
inline State g;

inline bool active() { return g.on; }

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
    return out;
}

inline Pose aim(ULONGLONG now) {
    if (now - g.since >= g.takes) return g.to;
    return between(g.from, g.to, static_cast<float>(now - g.since) / static_cast<float>(g.takes));
}

inline void apply() {
    CAM::SET_CAM_COORD(g.cam, g.now.at, FALSE);
    CAM::SET_CAM_ROT(g.cam, Vector3{toGame(g.now.pitch), 0.0f, toGame(g.now.yaw)}, 2, FALSE);
}

// Sends the camera to `to`, `ms` from now. `cut` puts it there at once.
inline void go(const Pose& to, ULONGLONG ms, bool cut) {
    const ULONGLONG now = GetTickCount64();
    g.from = cut ? to : aim(now);
    g.to = to;
    g.since = now;
    g.takes = cut ? 0 : ms;
    if (cut) g.now = to;
}

inline void stop(const Entity& player) {
    if (!g.on) return;
    CAM::SET_CAM_ACTIVE(g.cam, FALSE);
    CAM::RENDER_SCRIPT_CAMS(FALSE, FALSE, 0, TRUE, FALSE, 0);
    CAM::DESTROY_CAM(g.cam, FALSE);
    STREAMING::CLEAR_FOCUS();
    g.on = false;
    g.cam = -1;
    if (!player.valid()) return;
    ENTITY::FREEZE_ENTITY_POSITION(player, FALSE);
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
    apply();
    // Load the world around the camera, not around the player it left behind.
    STREAMING::SET_FOCUS_POS_AND_VEL(g.now.at, Vector3{});
}

}  // namespace freecam
