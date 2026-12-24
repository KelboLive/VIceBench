// Walking to a coordinate: the game's own path-finding walks the player there.
//
// The task and its arguments are the ones Kerosene's lab gives a ped
// (src/lab.cpp, "goto" and "run", MIT License, Copyright (c) 2026 ACDevkit and
// the Kerosene contributors). The rest follows auto_drive.h: it runs on the
// drawing fiber once a frame, never waits, and any movement key gives the
// player back.
#pragma once

#include "auto_drive.h"
#include "landing.h"
#include "main.h"
#include "natives.h"

#include <algorithm>
#include <cmath>
#include <string>

namespace autowalk {

constexpr float kStopRange = 2.5f;
constexpr float kPavementMax = 25.0f;  // a pavement further from the point than this isn't used
constexpr ULONGLONG kCheckMs = 100;
constexpr ULONGLONG kGraceMs = 1000;
constexpr float kMoved = 1.0f;         // less than this in kStuckMs is stuck
constexpr ULONGLONG kStuckMs = 6000;
constexpr int kMaxRetries = 4;

struct State {
    bool on = false;
    Vector3 target{};  // where it was asked to go
    Vector3 dest{};    // the pavement the task walks to
    float pace = 1.0f;
    ULONGLONG since = 0, next = 0, movedAt = 0;
    Vector3 movedFrom{};
    int retries = 0;
    std::string last = "not walking";
};
inline State g;

inline bool active() { return g.on; }

inline float remaining() {
    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!g.on || !player.valid()) return 0.0f;
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
    return std::min(autodrive::flat(at, g.dest), autodrive::flat(at, g.target));
}

// The game's walk, run and sprint, from metres a second.
inline float paceOf(float speed) { return speed < 2.5f ? 1.0f : speed < 5.0f ? 2.0f : 3.0f; }

// Points come from a map, along the middle of a street and with no height:
// put them on the ground, and on the pavement when there's one beside them.
inline Vector3 pavementNear(Vector3 to, float playerZ) {
    float ground = 0.0f;
    to.z = landing::groundAt(to.x, to.y, &ground) ? ground + 1.0f : playerZ;
    if (!nativeExists(0x75BE663549E37178ull)) return to;  // GET_SAFE_COORD_FOR_PED
    alignas(16) float pos[8] = {};
    if (!PATHFIND::GET_SAFE_COORD_FOR_PED(to, TRUE, reinterpret_cast<Any>(pos), 0)) return to;
    const Vector3 safe{pos[0], pos[1], pos[2]};
    const bool sane = std::isfinite(safe.x) && std::isfinite(safe.y) && std::isfinite(safe.z);
    return sane && autodrive::flat(safe, to) < kPavementMax ? safe : to;
}

// Every other try goes straight there, for places the path-finding won't.
inline void giveTask(const Entity& player) {
    if (g.retries % 2 == 0) {
        TASK::TASK_GO_TO_COORD_ANY_MEANS(player, g.dest, g.pace, Entity{}, FALSE, 0, -1.0f);
    } else {
        TASK::TASK_GO_STRAIGHT_TO_COORD(player, g.dest.x, g.dest.y, g.dest.z, g.pace, Any(20000), 0, Any(0), 0.5f, 0.0f, 0);
    }
}

inline void end(const char* why) {
    if (!g.on) return;
    g.on = false;
    g.last = why;
    const Entity player = PLAYER::PLAYER_PED_ID();
    if (player.valid()) TASK::CLEAR_PED_TASKS(player, FALSE, FALSE);
}

inline bool start(const Entity& player, const Vector3& to, float speed, std::string& why) {
    if (PED::IS_PED_IN_ANY_VEHICLE(player, FALSE, FALSE, FALSE)) {
        why = "get out of the vehicle first";
        return false;
    }
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
    if (autodrive::flat(at, to) < kStopRange) {
        why = "you're already there";
        return false;
    }
    g = State{};
    g.on = true;
    g.target = to;
    g.dest = pavementNear(to, at.z);
    g.pace = paceOf(speed);
    g.since = g.movedAt = GetTickCount64();
    g.movedFrom = at;
    g.last = "walking";
    giveTask(player);
    return true;
}

// Once a frame. `inputOurs` as in autodrive::tick.
inline void tick(bool inputOurs = false) {
    if (!g.on) return;
    const ULONGLONG now = GetTickCount64();
    if (!inputOurs && now - g.since > kGraceMs && autodrive::playerSteering()) return end("you took over");
    if (now < g.next) return;
    g.next = now + kCheckMs;

    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!player.valid() || PED::IS_PED_DEAD_OR_DYING(player, TRUE)) return end("you died");
    if (PED::IS_PED_IN_ANY_VEHICLE(player, FALSE, FALSE, FALSE)) return end("you got in a vehicle");
    if (remaining() < kStopRange) return end("arrived");

    const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
    if (autodrive::flat(at, g.movedFrom) >= kMoved) {
        g.movedFrom = at;
        g.movedAt = now;
        return;
    }
    if (now - g.movedAt < kStuckMs) return;
    if (++g.retries > kMaxRetries) return end("there's no way there on foot");
    g.movedAt = now;
    giveTask(player);
}

}  // namespace autowalk
