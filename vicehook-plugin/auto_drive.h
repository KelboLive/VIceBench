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
// A route is a list of points driven through without stopping: the task is
// given again for the next one while the car is still well short of the last,
// each on the lane that goes the route's way.
//
// Cars only. Boats, aircraft and trains need other tasks nobody has checked.
//
// Everything here runs on the drawing fiber, once a frame, and never waits.
#pragma once

#include "landing.h"
#include "main.h"
#include "natives.h"
#include "traffic.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <string>
#include <vector>

namespace autodrive {

// The game's driving-style bits, as Kerosene uses them. Calm stops at lights
// and keeps to its lane, so it's the default: it is the most repeatable.
constexpr int kStyleCalm = 786603;
constexpr float kDefaultSpeed = 15.0f;  // metres a second, about 55 km/h

// Calm and Getaway are Kerosene's. Fast goes round everything it can, stops for
// what it can't, and only leaves out the lights: 1 and 2 stop for vehicles and
// people, 4 to 32 steer around those, parked ones and things. Kerosene's own
// (786468) has only 4 and 32, and drives into whatever it can't swerve around.
constexpr int kStyleFast = 786432 | 1 | 2 | 4 | 8 | 16 | 32;
struct Style {
    const char* name;
    int flags;
    float aggression, speed;
};
constexpr Style kStyles[] = {{"Calm", kStyleCalm, 0.0f, 18.0f},
                             {"Fast", kStyleFast, 0.3f, 36.0f},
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
// Thrown off, or out of the windscreen: back on after a moment, or once they
// stopped tumbling.
constexpr ULONGLONG kThrownMs = 1500, kTumblingMs = 8000;
constexpr ULONGLONG kGotOutMs = 3000;  // the key for getting out was pressed this recently
constexpr int kMaxFalls = 8;           // since the last point of the route
// On a route:
constexpr float kAheadSeconds = 2.5f, kAheadMin = 45.0f, kAheadMax = 140.0f;  // when the next point takes over
constexpr float kLost = 150.0f;            // passed a point by less than this still counts as driven through
constexpr ULONGLONG kCirclingMs = 40000;   // moving, and no nearer to a point for this long: leave it out

// The task brakes for the place it was given. So on a straight stretch that's a
// later point of the route, and it's only given again when that comes near: a new
// one makes the driver choose his line again.
constexpr float kReach = 400.0f, kStraight = 0.94f;  // metres; the cosine of about 20 degrees
constexpr float kBrakeSeconds = 5.0f, kBrakeMin = 90.0f, kBrakeMax = 280.0f;

// Looking out for traffic. The driver is told to slow down, and if that isn't
// enough the car is held back itself, no harder than good brakes would.
constexpr ULONGLONG kLookOutMs = 100;
constexpr float kTooFast = 2.0f, kHardBrakes = 1.1f;  // over what's allowed; off the speed at each look

enum class Phase { Off, Driving, Stopping };

struct State {
    Phase phase = Phase::Off;
    Entity vehicle;
    Vector3 target{};  // where it was asked to go
    Vector3 dest{};    // the road node there
    Vector3 go{};      // the one the task drives to: that, or one further on
    size_t goAhead = 0;  // how many points further
    float speed = kDefaultSpeed;
    float stopRange = kDefaultStopRange;
    int style = kStyleCalm;
    bool slow = false;
    bool evade = false;    // drive a getaway for as long as the police are after you
    bool chased = false;
    ULONGLONG since = 0, next = 0, stillSince = 0, stopBy = 0;
    int retries = 0;
    ULONGLONG offSince = 0, outKey = 0;  // out of the seat; asked to get out
    int falls = 0;
    std::vector<Vector3> route;  // empty when it's going to one place
    size_t leg = 0;              // which of them `target` is
    bool loop = false, onRoad = false;
    Vector3 way{};               // which way the route goes at `target`
    float nearest = 0.0f;        // the closest it has been to `target`
    ULONGLONG nearestAt = 0;
    float allowed = traffic::kFree, told = 0.0f;  // by the traffic ahead; the last speed asked for
    ULONGLONG nextLook = 0;
    int brakes = 0;
    bool braking = false;
    float top = 0.0f, sum = 0.0f;  // metres a second, for `report`
    int samples = 0;
    std::string last = "not driving";  // how the last drive ended, for get_drive
};
inline State g;

// How a drive of some length went, for whoever watches. Emptied by the reader.
inline std::string report;
inline void log(const std::string& text) { logLine(("[VIceBench] " + text).c_str()); }
inline int kmh(float speed) { return static_cast<int>(speed * 3.6f + 0.5f); }

inline bool active() { return g.phase != Phase::Off; }

inline float flat(const Vector3& a, const Vector3& b) { return std::hypot(a.x - b.x, a.y - b.y); }

// Metres to the place it's driving to, by the nearer of the road node and the
// point asked for.
inline float toTarget() {
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(g.vehicle, FALSE);
    return std::min(flat(at, g.dest), flat(at, g.target));
}

// Metres left to the destination, or to the end of the route.
inline float remaining() {
    if (!active() || !ENTITY::DOES_ENTITY_EXIST(g.vehicle)) return 0.0f;
    float left = toTarget();
    for (size_t i = g.leg + 1; i < g.route.size(); ++i) left += flat(g.route[i - 1], g.route[i]);
    return left;
}

inline bool lastLeg() { return !g.loop && g.leg + 1 >= g.route.size(); }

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

// The road node to drive to at `to` when the route goes `way` there. The
// nearest one can belong to the other side of the road, and the driver would
// go a long way round to reach it. Cars keep right, so it's looked for there
// too, and one that goes the route's way wins.
inline bool laneNear(const Vector3& to, float carZ, const Vector3& way, Vector3* node) {
    float best = 1e9f;
    for (const float aside : {0.0f, 8.0f, 16.0f, 26.0f}) {
        Vector3 found{};
        float runs = 0.0f;
        if (!nodeNear(Vector3{to.x + way.y * aside, to.y - way.x * aside, to.z}, carZ, &found, &runs)) continue;
        const bool against = -std::sin(runs) * way.x + std::cos(runs) * way.y < -0.3f;
        const float price = flat(found, to) + (against ? 60.0f : 0.0f);
        if (price < best - 0.5f) best = price, *node = found;
    }
    return best < 1e9f;
}

inline int styleNow() { return g.chased ? kStyles[2].flags : g.style; }
inline float cruise() {
    const float speed = g.chased ? std::max(g.speed, kStyles[2].speed) : g.speed;
    return std::min(g.slow ? std::min(speed, kSlowSpeed) : speed, g.allowed);
}

// 1: never knocked off, 0: as usual (Kerosene's Never Fall Off Bike).
inline void holdOn(const Entity& player, bool on) {
    if (player.valid() && nativeExists(0xE4B883B7859ACA96ull)) PED::SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE(player, on ? 1 : 0);
}

// Where the task goes from here: along the route for as long as it's straight.
inline void lookAhead() {
    g.go = g.dest;
    g.goAhead = 0;
    if (g.route.empty() || !g.onRoad) return;
    const size_t n = g.route.size();
    Vector3 way = g.way;
    float soFar = 0.0f;
    for (size_t ahead = 1; ahead < n && (g.loop || g.leg + ahead < n); ++ahead) {
        const Vector3 &from = g.route[(g.leg + ahead - 1) % n], &to = g.route[(g.leg + ahead) % n];
        const float length = flat(from, to);
        if (length < 1.0f || (soFar += length) > kReach) return;
        const Vector3 leg{(to.x - from.x) / length, (to.y - from.y) / length, 0.0f};
        Vector3 node{};
        if (leg.x * way.x + leg.y * way.y < kStraight || !laneNear(to, g.dest.z, leg, &node)) return;
        g.go = node;
        g.goAhead = ahead;
    }
}

inline void giveTask(const Entity& player) {
    lookAhead();
    PED::SET_DRIVER_ABILITY(player, 1.0f);
    PED::SET_DRIVER_AGGRESSIVENESS(player, aggressionOf(styleNow()));
    TASK::TASK_VEHICLE_DRIVE_TO_COORD(player, g.vehicle, g.go, cruise(), 1, 0, styleNow(), g.stopRange * 0.5f, -1.0f);
    TASK::SET_DRIVE_TASK_DRIVING_STYLE(player, static_cast<Hash>(styleNow()));
    TASK::SET_DRIVE_TASK_CRUISE_SPEED(player, g.told = cruise());
}

// Makes `leg` of the route the place to drive to.
inline void aimAt(size_t leg, const Vector3& from) {
    const size_t n = g.route.size();
    g.leg = leg;
    g.target = g.route[leg];
    const Vector3& before = leg > 0 ? g.route[leg - 1] : from;
    const Vector3& after = leg + 1 < n ? g.route[leg + 1] : g.loop ? g.route[0] : g.target;
    const float length = flat(before, after);
    g.way = length > 1.0f ? Vector3{(after.x - before.x) / length, (after.y - before.y) / length, 0.0f} : Vector3{};
    g.dest = g.target;
    g.onRoad = laneNear(g.target, from.z, g.way, &g.dest);
    g.slow = false;
    g.nearest = 1e9f;
}

// Whether the point it's driving to is behind it, or near enough for the next.
inline bool through(const Vector3& at, float speed) {
    if (lastLeg()) return false;
    const float left = toTarget();
    if (left < std::clamp(speed * kAheadSeconds, kAheadMin, kAheadMax)) return true;
    return left < kLost && (at.x - g.target.x) * g.way.x + (at.y - g.target.y) * g.way.y > 0.0f;
}

// Before he brakes for where the task goes: further on, if the road is straight.
inline void reachOn(const Entity& player, const Vector3& at, float speed) {
    if (g.route.empty() || flat(at, g.go) > std::clamp(speed * kBrakeSeconds, kBrakeMin, kBrakeMax)) return;
    const Vector3 before = g.go;
    lookAhead();
    if (flat(before, g.go) > 1.0f) giveTask(player);
}

// `keepOn`: the driver is getting on fine.
inline void nextLeg(const Entity& player, const Vector3& at, float speed, bool keepOn = false) {
    // Points can be closer together than a fast car needs to look ahead.
    size_t passed = 0;
    while (passed < g.route.size()) {
        aimAt((g.leg + 1) % g.route.size(), at);
        ++passed;
        if (!through(at, speed)) break;
    }
    g.falls = 0;
    if (!keepOn || passed > g.goAhead) return giveTask(player);
    // On its way to one after this.
    g.goAhead -= passed;
    reachOn(player, at, speed);
}

// Wedged against something: back on the road where it is, facing the route.
inline bool freeCar(const Vector3& at) {
    Vector3 node{};
    const float length = flat(at, g.dest);
    const Vector3 way = length > 1.0f ? Vector3{(g.dest.x - at.x) / length, (g.dest.y - at.y) / length, 0.0f} : g.way;
    if (!laneNear(at, at.z, way, &node) || flat(node, at) > 60.0f || std::fabs(node.z - at.z) > 8.0f) return false;
    landing::place(g.vehicle, Vector3{node.x, node.y, node.z + 1.0f});
    ENTITY::SET_ENTITY_HEADING(g.vehicle, std::atan2(-way.x, way.y));
    return true;
}

inline void end(const char* why);

// Out of the seat without having asked for it. Puts the vehicle back on its
// wheels and the player back on it; tick() goes on once they sit.
inline void backOn(const Entity& player, ULONGLONG now) {
    if (g.offSince == 0) g.offSince = now;
    const ULONGLONG off = now - g.offSince;
    if (off < kThrownMs || (off < kTumblingMs && PED::IS_PED_RAGDOLL(player))) return;
    if (ENTITY::IS_ENTITY_DEAD(g.vehicle)) return end("the vehicle is wrecked");
    log("drive: off the vehicle, back on");
    if (++g.falls > kMaxFalls) return end("you kept falling off");
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(g.vehicle, FALSE);
    if (!freeCar(at)) {
        landing::place(g.vehicle, Vector3{at.x, at.y, at.z + 0.5f});
        ENTITY::SET_ENTITY_HEADING(g.vehicle, ENTITY::GET_ENTITY_HEADING(g.vehicle));  // upright, too
    }
    if (nativeExists(0xFE1F80AD8D9CCCDAull)) VEHICLE::SET_VEHICLE_ON_GROUND_PROPERLY(g.vehicle, TRUE, 0, FALSE);
    VEHICLE::SET_VEHICLE_FIXED(g.vehicle);
    VEHICLE::SET_VEHICLE_FORWARD_SPEED(g.vehicle, 0.0f, FALSE);
    VEHICLE::SET_VEHICLE_ENGINE_ON(g.vehicle, TRUE, TRUE, FALSE);
    PED::SET_PED_INTO_VEHICLE(player, g.vehicle, -1);
    g.offSince = now;  // not seated by the next check: again after a while
}

inline void end(const char* why) {
    if (!active()) return;
    g.phase = Phase::Off;
    g.last = why;
    if (g.samples > 0) {
        const std::string speeds = std::to_string(kmh(g.sum / static_cast<float>(g.samples))) + " km/h on average, " +
                                   std::to_string(kmh(g.top)) + " at most";
        log("drive: " + std::string(why) + ", asked for " + std::to_string(kmh(g.speed)) + " km/h, " + speeds + ", braked for traffic " + std::to_string(g.brakes) + " times");
        if (g.samples > 40) report = speeds;
    }
    const Entity player = PLAYER::PLAYER_PED_ID();
    // Not _IMMEDIATELY: that would pull the player out of the seat.
    if (player.valid()) TASK::CLEAR_PED_TASKS(player, FALSE, FALSE);
    holdOn(player, false);
    g.vehicle = Entity{};
    g.route.clear();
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
    g.route.clear();
    g.leg = 0;
    g.loop = false;
    g.phase = Phase::Off;  // the new task takes over from the old one without a stop
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(v, FALSE);
    g.vehicle = v;
    g.target = to;
    g.dest = roadNear(to, at.z);
    g.speed = std::clamp(speed, kMinSpeed, kMaxSpeed);
    g.top = g.sum = 0.0f;
    g.allowed = traffic::kFree;
    g.brakes = 0;
    g.braking = false;
    g.samples = 0;
    g.stopRange = std::clamp(stopRange, 3.0f, 100.0f);
    g.style = style;
    g.slow = false;
    g.evade = evade;
    g.chased = false;
    g.retries = g.falls = 0;
    g.stillSince = g.offSince = g.outKey = 0;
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
    holdOn(player, true);
    giveTask(player);
    return true;
}

// Drives through every point of `route` to the last, or round and round. Where
// the car is already is left out.
inline bool startRoute(const Entity& player, std::vector<Vector3> route, float speed, int style, bool loop, std::string& why) {
    if (route.empty()) {
        why = "the route is empty";
        return false;
    }
    if (!start(player, route.back(), speed, style, kDefaultStopRange, why) && !(route.size() > 1 && why == "you're already there")) return false;
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(PED::GET_VEHICLE_PED_IS_USING(player, FALSE), FALSE);
    g.vehicle = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
    g.phase = Phase::Driving;
    g.last = "driving";
    holdOn(player, true);
    g.route = std::move(route);
    g.loop = loop && g.route.size() > 1;
    aimAt(0, at);
    if (!lastLeg() && flat(at, g.target) < kAheadMin) aimAt(1, at);
    g.nearestAt = g.since;
    giveTask(player);
    return true;
}

inline bool readPad(VhPad& pad) {
    using GetPad = BOOL (*)(VhPad*);
    static const auto getPad = reinterpret_cast<GetPad>(
        reinterpret_cast<void*>(GetProcAddress(GetModuleHandleW(L"ViceHook.dll"), "getPadState")));  // ViceHook 0.6.0+
    return getPad && getPad(&pad);
}

// W A S D, Space, the left stick or a trigger: the person wants the wheel.
inline bool playerSteering() {
    constexpr int kKeys[] = {'W', 'A', 'S', 'D', VK_SPACE};
    for (const int key : kKeys) {
        if (GetAsyncKeyState(key) & 0x8000) return true;
    }
    VhPad pad{};
    if (!readPad(pad)) return false;
    constexpr int kStick = 16000, kTrigger = 60;  // well past a resting thumb
    return std::abs(static_cast<int>(pad.thumbLX)) > kStick || std::abs(static_cast<int>(pad.thumbLY)) > kStick ||
           pad.leftTrigger > kTrigger || pad.rightTrigger > kTrigger;
}

// F, Enter or Y: they're getting out themselves.
inline bool playerGettingOut() {
    if ((GetAsyncKeyState('F') | GetAsyncKeyState(VK_RETURN)) & 0x8000) return true;
    VhPad pad{};
    return readPad(pad) && (pad.buttons & 0x8000) != 0;
}

inline void lookOut(const Entity& player, ULONGLONG now) {
    if (now < g.nextLook) return;
    g.nextLook = now + kLookOutMs;
    const float speed = ENTITY::GET_ENTITY_SPEED(g.vehicle);
    // A getaway goes through whatever there is.
    g.allowed = styleNow() == kStyles[2].flags ? traffic::kFree : traffic::allowed(player, g.vehicle, speed);
    const float wanted = cruise();
    if (std::fabs(wanted - g.told) > 0.5f) TASK::SET_DRIVE_TASK_CRUISE_SPEED(player, g.told = wanted);
    const bool braking = speed > g.allowed + kTooFast;
    if (braking) VEHICLE::SET_VEHICLE_FORWARD_SPEED(g.vehicle, std::max(g.allowed, speed - kHardBrakes), FALSE);
    if (braking && !g.braking) ++g.brakes;
    g.braking = braking;
}

// Once a frame. `inputOurs` is true while something else owns the keyboard
// (a menu, a replay), when a driving key isn't the person taking over.
inline void tick(bool inputOurs = false) {
    if (!active()) return;
    const ULONGLONG now = GetTickCount64();
    if (!inputOurs && now - g.since > kGraceMs && playerSteering()) return end("you took the wheel");
    if (!inputOurs && playerGettingOut()) g.outKey = now;
    if (g.phase == Phase::Driving && g.offSince == 0 && ENTITY::DOES_ENTITY_EXIST(g.vehicle)) lookOut(PLAYER::PLAYER_PED_ID(), now);
    if (now < g.next) return;
    g.next = now + (g.phase == Phase::Driving ? kCheckMs : 100);

    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!player.valid() || PED::IS_PED_DEAD_OR_DYING(player, TRUE)) return end("you died");
    if (!ENTITY::DOES_ENTITY_EXIST(g.vehicle)) return end("the vehicle is gone");
    if (VEHICLE::GET_PED_IN_VEHICLE_SEAT(g.vehicle, -1) != player) {
        const bool asked = g.outKey != 0 && now - g.outKey < kGotOutMs;
        if (asked || g.phase == Phase::Stopping || PED::IS_PED_IN_ANY_VEHICLE(player, FALSE, FALSE, FALSE))
            return end("you left the driver's seat");
        return backOn(player, now);
    }
    if (g.offSince != 0) {
        g.offSince = g.stillSince = 0;
        g.nearestAt = now;
        giveTask(player);
    }
    // Again and again: getting on, or the game itself, can set it back.
    holdOn(player, true);
    const float speed = ENTITY::GET_ENTITY_SPEED(g.vehicle);
    g.top = std::max(g.top, speed);
    g.sum += speed;
    ++g.samples;

    if (g.phase == Phase::Stopping) {
        if (speed < 1.0f || now > g.stopBy) {
            VEHICLE::SET_VEHICLE_FORWARD_SPEED(g.vehicle, 0.0f, FALSE);
            return end("arrived");
        }
        VEHICLE::SET_VEHICLE_FORWARD_SPEED(g.vehicle, speed * 0.75f, FALSE);
        return;
    }

    const Vector3 at = ENTITY::GET_ENTITY_COORDS(g.vehicle, FALSE);
    if (through(at, speed)) {
        g.nearestAt = now;
        return nextLeg(player, at, speed, true);
    }
    if (!g.route.empty() && !g.onRoad) {
        // The roads there weren't loaded when it set off.
        g.onRoad = laneNear(g.target, at.z, g.way, &g.dest);
        if (g.onRoad) giveTask(player);
    }
    if (speed > 5.0f) reachOn(player, at, speed);
    const float left = toTarget();
    if (left < g.nearest - 5.0f) g.nearest = left, g.nearestAt = now;
    if (left < g.stopRange) {
        TASK::CLEAR_PED_TASKS(player, FALSE, FALSE);
        g.phase = Phase::Stopping;
        g.stopBy = now + kStoppingMs;
        return;
    }
    if (lastLeg() && !g.slow && left < kSlowDownAt && g.speed > kSlowSpeed) {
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
        if (!lastLeg() && now - g.nearestAt > kCirclingMs) {
            // Round and round a point it can't get to.
            g.nearestAt = now;
            nextLeg(player, at, speed);
        }
        return;
    }
    if (g.stillSince == 0) g.stillSince = now;
    const bool calm = styleNow() == kStyleCalm;
    if (now - g.stillSince < (calm ? kStuckMs : kStuckHurriedMs)) return;
    if (++g.retries > (calm ? kMaxRetries : kMaxHurriedRetries)) return end("the car isn't moving (no road route?)");
    g.stillSince = g.nearestAt = now;
    log("drive: stuck, try " + std::to_string(g.retries));
    // Asking again is enough most of the time. Then the next point, and then
    // the car itself needs a hand.
    if (g.retries == 2 && !lastLeg()) return nextLeg(player, at, speed);
    if (g.retries >= 3 && !g.route.empty()) freeCar(at);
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
