// Driving to a coordinate: the game's own driver AI takes the wheel.
//
// Adapted from Kerosene's Auto Drive (src/autodrive.cpp, MIT License,
// Copyright (c) 2026 ACDevkit and the Kerosene contributors, from
// akarakalp's pull request #94), whose car driving was checked in game. What
// matters and is kept from there: the task's own arguments (mode 1, stop
// range, -1 for the last one), the driving style and cruise speed set again
// after the task, a destination snapped to the nearest road node (a point off
// the road leaves the task circling), slowing down for the last stretch, and
// a long wait at a red light not counting as stuck.
//
// Cars only. Boats, aircraft and trains need other tasks nobody has checked.
//
// Everything here runs on the drawing fiber, once a frame, and never waits.
#pragma once

#include "landing.h"
#include "main.h"
#include "natives.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <string>

namespace autodrive {

// The game's driving-style bits, as Kerosene uses them. Calm stops at lights
// and keeps to its lane, so it's the default: it is the most repeatable.
constexpr int kStyleCalm = 786603;
constexpr float kDefaultSpeed = 15.0f;  // metres a second, about 55 km/h

// Kerosene's own set: goes round traffic and runs red lights, or cuts through
// anywhere as fast as it can.
struct Style {
    const char* name;
    int flags;
    float aggression, speed;
};
constexpr Style kStyles[] = {{"Calm", kStyleCalm, 0.0f, 18.0f},
                             {"Fast", 786468, 0.5f, 36.0f},
                             {"Getaway", 1074528293 | 256 | 512 | 2097152, 1.0f, 55.0f}};
constexpr int kStyleCount = 3;
inline float aggressionOf(int flags) {
    for (const Style& s : kStyles)
        if (s.flags == flags) return s.aggression;
    return 1.0f;
}
constexpr float kMinSpeed = 3.0f;
constexpr float kMaxSpeed = 70.0f;
constexpr float kDefaultStopRange = 15.0f;

constexpr float kSlowDownAt = 80.0f;   // metres left: ease off
constexpr float kSlowSpeed = 11.0f;    // no faster than this on the last stretch
constexpr float kSnapMax = 120.0f;     // a road node further from the target than this isn't used
constexpr ULONGLONG kCheckMs = 250;
constexpr ULONGLONG kGraceMs = 1000;   // driving keys ignored right after the start
constexpr ULONGLONG kStuckMs = 30000;  // red lights and queues are long; the task is given again after this
constexpr ULONGLONG kStoppingMs = 4000;
constexpr ULONGLONG kStuckHurriedMs = 5000;  // nothing to wait for when it doesn't stop at lights
constexpr int kMaxRetries = 5, kMaxHurriedRetries = 20;

enum class Phase { Off, Driving, Stopping };

struct State {
    Phase phase = Phase::Off;
    Entity vehicle;
    Vector3 target{};  // where it was asked to go
    Vector3 dest{};    // the road node the task drives to
    float speed = kDefaultSpeed;
    float stopRange = kDefaultStopRange;
    int style = kStyleCalm;
    bool slow = false;
    bool evade = false;    // drive a getaway for as long as the police are after you
    bool chased = false;
    ULONGLONG since = 0, next = 0, stillSince = 0, stopBy = 0;
    int retries = 0;
    std::string last = "not driving";  // how the last drive ended, for get_drive
};
inline State g;

inline bool active() { return g.phase != Phase::Off; }

inline float flat(const Vector3& a, const Vector3& b) { return std::hypot(a.x - b.x, a.y - b.y); }

// Metres left to the destination, by the nearer of the road node and the
// point asked for.
inline float remaining() {
    if (!active() || !ENTITY::DOES_ENTITY_EXIST(g.vehicle)) return 0.0f;
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(g.vehicle, FALSE);
    return std::min(flat(at, g.dest), flat(at, g.target));
}

// Model keys are 64-bit in this game; the SDK's Hash version of
// GET_ENTITY_MODEL would cut them in half.
inline bool isRoadVehicle(const Entity& v) {
    const uint64_t model = vh::invoke<uint64_t>(0x6DEF2C9A2589560Cull, v);  // GET_ENTITY_MODEL
    const bool boat = (vh::invoke<uint64_t>(0xA48BC4EA86630383ull, model) & 0xFF) != 0;   // IS_THIS_MODEL_A_BOAT
    const bool train = (vh::invoke<uint64_t>(0x3E120E8B03F73707ull, model) & 0xFF) != 0;  // IS_THIS_MODEL_A_TRAIN
    return !boat && !train;
}

// The road node nearest `to`, and which way the road runs there (radians).
// Tried at the target's height and at the car's, because map positions often
// have no height. False when there's none close enough.
inline bool nodeNear(const Vector3& to, float carZ, Vector3* node, float* heading) {
    if (!nativeExists(0x34DBCCABDC3002B3ull)) return false;
    float bestDistance = kSnapMax;
    for (const float z : {to.z, carZ}) {
        alignas(16) float pos[8] = {};
        alignas(16) float way[4] = {};
        const Vector3 probe{to.x, to.y, z};
        if (!PATHFIND::GET_CLOSEST_VEHICLE_NODE_WITH_HEADING(probe, reinterpret_cast<Any>(pos), reinterpret_cast<Any>(way),
                                                             1, 3.0f, FALSE)) {
            continue;
        }
        if (!std::isfinite(pos[0]) || !std::isfinite(pos[1]) || !std::isfinite(pos[2])) continue;
        const Vector3 found{pos[0], pos[1], pos[2]};
        const float d = flat(found, to);
        if (d >= bestDistance) continue;
        bestDistance = d;
        *node = found;
        *heading = !std::isfinite(way[0]) ? 0.0f : std::fabs(way[0]) > 6.3f ? way[0] * 0.0174533f : way[0];
    }
    return bestDistance < kSnapMax;
}

inline Vector3 roadNear(const Vector3& to, float carZ) {
    Vector3 node = to;
    float ignored = 0.0f;
    nodeNear(to, carZ, &node, &ignored);
    return node;
}

inline int styleNow() { return g.chased ? kStyles[2].flags : g.style; }
inline float cruise() {
    const float speed = g.chased ? std::max(g.speed, kStyles[2].speed) : g.speed;
    return g.slow ? std::min(speed, kSlowSpeed) : speed;
}

inline void giveTask(const Entity& player) {
    PED::SET_DRIVER_ABILITY(player, 1.0f);
    PED::SET_DRIVER_AGGRESSIVENESS(player, aggressionOf(styleNow()));
    TASK::TASK_VEHICLE_DRIVE_TO_COORD(player, g.vehicle, g.dest, cruise(), 1, 0, styleNow(), g.stopRange * 0.5f, -1.0f);
    TASK::SET_DRIVE_TASK_DRIVING_STYLE(player, static_cast<Hash>(styleNow()));
    TASK::SET_DRIVE_TASK_CRUISE_SPEED(player, cruise());
}

inline void end(const char* why) {
    if (!active()) return;
    g.phase = Phase::Off;
    g.last = why;
    const Entity player = PLAYER::PLAYER_PED_ID();
    // Not _IMMEDIATELY: that would pull the player out of the seat.
    if (player.valid()) TASK::CLEAR_PED_TASKS(player, FALSE, FALSE);
    g.vehicle = Entity{};
}

// Starts a drive. False with the reason in `why` when it can't.
inline bool start(const Entity& player, const Vector3& to, float speed, int style, float stopRange, std::string& why, bool evade = false) {
    if (!PED::IS_PED_IN_ANY_VEHICLE(player, FALSE, FALSE, FALSE)) {
        why = "get in a vehicle first";
        return false;
    }
    const Entity v = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
    if (!v.valid() || VEHICLE::GET_PED_IN_VEHICLE_SEAT(v, -1) != player) {
        why = "get in the driver's seat first";
        return false;
    }
    if (!isRoadVehicle(v)) {
        why = "this only drives cars and other road vehicles";
        return false;
    }
    const bool was = active();
    g.phase = Phase::Off;  // the new task takes over from the old one without a stop
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(v, FALSE);
    g.vehicle = v;
    g.target = to;
    g.dest = roadNear(to, at.z);
    g.speed = std::clamp(speed, kMinSpeed, kMaxSpeed);
    g.stopRange = std::clamp(stopRange, 3.0f, 100.0f);
    g.style = style;
    g.slow = false;
    g.evade = evade;
    g.chased = false;
    g.retries = 0;
    g.stillSince = 0;
    g.since = GetTickCount64();
    g.next = 0;
    if (std::min(flat(at, g.dest), flat(at, g.target)) < g.stopRange) {
        why = "you're already there";
        if (was) TASK::CLEAR_PED_TASKS(player, FALSE, FALSE);
        g.vehicle = Entity{};
        return false;
    }
    g.phase = Phase::Driving;
    g.last = "driving";
    giveTask(player);
    return true;
}

// W A S D, Space, the left stick or a trigger: the person wants the wheel.
inline bool playerSteering() {
    constexpr int kKeys[] = {'W', 'A', 'S', 'D', VK_SPACE};
    for (const int key : kKeys) {
        if (GetAsyncKeyState(key) & 0x8000) return true;
    }
    using GetPad = BOOL (*)(VhPad*);
    static const auto getPad = reinterpret_cast<GetPad>(
        reinterpret_cast<void*>(GetProcAddress(GetModuleHandleW(L"ViceHook.dll"), "getPadState")));  // ViceHook 0.6.0+
    VhPad pad{};
    if (!getPad || !getPad(&pad)) return false;
    constexpr int kStick = 16000, kTrigger = 60;  // well past a resting thumb
    return std::abs(static_cast<int>(pad.thumbLX)) > kStick || std::abs(static_cast<int>(pad.thumbLY)) > kStick ||
           pad.leftTrigger > kTrigger || pad.rightTrigger > kTrigger;
}

// Once a frame. `inputOurs` is true while something else owns the keyboard
// (a menu, a replay), when a driving key isn't the person taking over.
inline void tick(bool inputOurs = false) {
    if (!active()) return;
    const ULONGLONG now = GetTickCount64();
    if (!inputOurs && now - g.since > kGraceMs && playerSteering()) return end("you took the wheel");
    if (now < g.next) return;
    g.next = now + (g.phase == Phase::Driving ? kCheckMs : 100);

    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!player.valid() || PED::IS_PED_DEAD_OR_DYING(player, TRUE)) return end("you died");
    if (!ENTITY::DOES_ENTITY_EXIST(g.vehicle) || VEHICLE::GET_PED_IN_VEHICLE_SEAT(g.vehicle, -1) != player) {
        return end("you left the driver's seat");
    }
    const float speed = ENTITY::GET_ENTITY_SPEED(g.vehicle);

    if (g.phase == Phase::Stopping) {
        if (speed < 1.0f || now > g.stopBy) {
            VEHICLE::SET_VEHICLE_FORWARD_SPEED(g.vehicle, 0.0f, FALSE);
            return end("arrived");
        }
        VEHICLE::SET_VEHICLE_FORWARD_SPEED(g.vehicle, speed * 0.75f, FALSE);
        return;
    }

    const float left = remaining();
    if (left < g.stopRange) {
        TASK::CLEAR_PED_TASKS(player, FALSE, FALSE);
        g.phase = Phase::Stopping;
        g.stopBy = now + kStoppingMs;
        return;
    }
    if (!g.slow && left < kSlowDownAt && g.speed > kSlowSpeed) {
        g.slow = true;
        TASK::SET_DRIVE_TASK_CRUISE_SPEED(player, cruise());
    }
    if (g.evade) {
        // By the player's index, not their ped (see actions::wanted).
        const bool chased = vh::invoke<int>(0xF6740262543ACD06ull, PLAYER::GET_PLAYER_INDEX()) > 0;
        if (chased != g.chased) {
            g.chased = chased;
            g.stillSince = 0;
            giveTask(player);
        }
    }
    if (speed >= 0.5f) {
        g.stillSince = 0;
        if (speed > 5.0f) g.retries = 0;
        return;
    }
    if (g.stillSince == 0) g.stillSince = now;
    const bool calm = styleNow() == kStyleCalm;
    if (now - g.stillSince < (calm ? kStuckMs : kStuckHurriedMs)) return;
    if (++g.retries > (calm ? kMaxRetries : kMaxHurriedRetries)) return end("the car isn't moving (no road route?)");
    g.stillSince = now;
    giveTask(player);
}

// Where a drive planned on a map starts: `x`, `y` on a road, with no height.
// Takes the player there so the roads load, then gives the spot on the road
// and the way along it nearest to `heading`. Waits, so only on the command
// fiber.
inline bool roadStart(const Entity& mover, float x, float y, float heading, Vector3* at, float* way, std::string& why) {
    const landing::Result there = landing::land(mover, Vector3{x, y, 0.0f}, true, &heading, false);
    if (!there.ok) {
        why = there.message;
        return false;
    }
    Vector3 node{};
    float runs = 0.0f;
    for (int waited = 0; !nodeNear(Vector3{x, y, there.at.z}, there.at.z, &node, &runs); waited += 100) {
        if (waited >= 3000) {
            why = "there's no road near the start";
            return false;
        }
        WAIT(100);
    }
    constexpr float kPi = 3.14159265f;
    if (std::fabs(std::remainder(runs - heading, 2 * kPi)) > kPi / 2) runs = std::remainder(runs + kPi, 2 * kPi);
    float ground = 0.0f;  // the highest surface: a bridge over the road isn't the road
    const bool level = landing::groundAt(node.x, node.y, &ground) && std::fabs(ground - node.z) < 2.0f;
    *at = Vector3{node.x, node.y, (level ? ground : node.z) + 1.0f};
    *way = runs;
    return true;
}

}  // namespace autodrive
