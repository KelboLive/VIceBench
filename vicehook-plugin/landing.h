// Landing after a teleport: arrive on the ground, never under it.
//
// Adapted from Kerosene's teleport landing (src/teleport.cpp, MIT License,
// Copyright (c) 2026 ACDevkit and the Kerosene contributors). The problem it
// solves: a map position has no height, and the game only loads solid ground
// around where the player already is. Moving someone straight to a height
// nobody checked puts them inside a hill or lets them fall through the map.
//
// So for a spot without a height:
//  1. The player (or their vehicle) is held still low over the spot, at a few
//     heights in turn, until the ground there has loaded.
//  2. They're put just above the highest solid surface once the answer stays
//     the same. A roof counts. Where the game reports water, its surface.
//  3. If the ground never loads (off the map), they go back where they were.
// An exact spot (a captured position) skips the search but is held the same
// way until its ground has loaded.
//
// Either way they're watched for a moment afterwards, and anyone who sinks
// through is put back on top, twice at most, then returned to where they were.
//
// land() and watch() wait, so they belong on the command fiber, never on the
// one that draws.
#pragma once

#include "main.h"
#include "natives.h"

#include <algorithm>
#include <cmath>
#include <string>

namespace landing {

struct Step {
    float height;
    ULONGLONG ms;
};
// Most of Leonida is lower than 40 m; the rest are for its hills.
constexpr Step kSteps[] = {{40.0f, 1400}, {140.0f, 700}, {8.0f, 700}, {280.0f, 600}, {450.0f, 600}, {650.0f, 600}, {850.0f, 600}};
constexpr ULONGLONG kSearchMs = 10000;
constexpr ULONGLONG kSettleMinMs = 200, kSettleMaxMs = 1500;
constexpr ULONGLONG kExactMinMs = 250, kExactMaxMs = 3000;
constexpr ULONGLONG kWatchMs = 2500;

struct Result {
    bool ok = false;
    bool water = false;
    Vector3 at{};
    std::string message;
};

struct Watch {
    bool on = false;
    Entity e;
    Vector3 at{};
    float floor = 0.0f;  // below this they've fallen through
    Vector3 home{};
    float homeHeading = 0.0f;
    bool keepFrozen = false;
    ULONGLONG until = 0;
    int rescues = 0;
};
inline Watch g_watch;

inline bool usable(const Entity& e) { return e.valid() && ENTITY::DOES_ENTITY_EXIST(e) && !ENTITY::IS_ENTITY_DEAD(e); }

inline void place(const Entity& e, const Vector3& p) {
    ENTITY::SET_ENTITY_COORDS(e, p, FALSE, FALSE, FALSE, FALSE, -1.0f);
}

inline void release(const Entity& e, bool keepFrozen) {
    if (!e.valid() || !ENTITY::DOES_ENTITY_EXIST(e)) return;
    ENTITY::FREEZE_ENTITY_POSITION(e, keepFrozen ? TRUE : FALSE);
    ENTITY::SET_ENTITY_VELOCITY(e, Vector3{});
}

// The highest solid surface at x, y. Only answers where the ground has loaded.
inline bool groundAt(float x, float y, float* z) {
    alignas(16) float found[4] = {};
    alignas(16) float normal[4] = {};
    if (!MISC::GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD(Vector3{x, y, 1000.0f}, reinterpret_cast<Any>(found),
                                                    reinterpret_cast<Any>(normal))) {
        return false;
    }
    *z = found[0];
    return std::isfinite(*z);
}

inline bool waterAt(float x, float y, float ground, float* out) {
    if (!nativeExists(0x5D9D3FC0230C96F5ull)) return false;  // GET_WATER_HEIGHT_NO_WAVES
    for (const float ref : {ground + 3.0f, std::max(ground, 0.0f) + 40.0f}) {
        alignas(16) float h[4] = {};
        if (!WATER::GET_WATER_HEIGHT_NO_WAVES(Vector3{x, y, ref}, reinterpret_cast<Any>(h))) continue;
        const float w = h[0];
        if (std::isfinite(w) && w > ground + 0.3f && w < ground + 80.0f && w > -20.0f && w < 300.0f) {
            *out = w;
            return true;
        }
    }
    return false;
}

// How far above the ground the entity's own origin sits: about 1 m for a
// person, a vehicle's model says its own.
inline float lift(const Entity& e) {
    if (ENTITY::IS_ENTITY_A_PED(e)) return 1.0f;
    alignas(16) float low[8] = {};
    alignas(16) float high[8] = {};
    const uint64_t model = vh::invoke<uint64_t>(0x6DEF2C9A2589560Cull, e);  // GET_ENTITY_MODEL, 64-bit here
    vh::invoke<void>(0x2FAB58182347222Aull, model, reinterpret_cast<Any>(low), reinterpret_cast<Any>(high));  // GET_MODEL_DIMENSIONS
    const bool sane = std::isfinite(low[2]) && low[2] < 0.0f && low[2] > -6.0f;
    return (sane ? -low[2] : 1.0f) + 0.3f;
}

inline bool collisionLoaded(const Entity& e) { return ENTITY::HAS_COLLISION_LOADED_AROUND_ENTITY(e) != FALSE; }

// Holds e at p until the ground there has loaded, by the game's word or by
// the probe answering for a while.
inline bool holdUntilLoaded(const Entity& e, const Vector3& p, const float* heading, ULONGLONG minMs, ULONGLONG maxMs) {
    const ULONGLONG start = GetTickCount64();
    ULONGLONG probed = 0;
    ENTITY::FREEZE_ENTITY_POSITION(e, TRUE);
    place(e, p);
    if (heading) ENTITY::SET_ENTITY_HEADING(e, *heading);
    for (;;) {
        if (!usable(e)) return false;
        const ULONGLONG now = GetTickCount64();
        STREAMING::REQUEST_COLLISION_AT_COORD(p);
        place(e, p);  // the game can nudge a frozen ped
        float ignored = 0.0f;
        if (!groundAt(p.x, p.y, &ignored)) probed = 0;
        else if (probed == 0) probed = now;
        if (now - start >= minMs && (collisionLoaded(e) || (probed != 0 && now - probed >= 600))) return true;
        if (now - start >= maxMs) return false;
        WAIT(0);
    }
}

// Holds e over x, y until the ground loads, then until the answer settles.
inline bool findGround(const Entity& e, float x, float y, float* ground) {
    const ULONGLONG start = GetTickCount64();
    const auto spent = [start] { return GetTickCount64() - start; };
    ENTITY::FREEZE_ENTITY_POSITION(e, TRUE);
    float z = 0.0f;
    bool have = false;
    while (!have && spent() < kSearchMs) {
        for (const Step& step : kSteps) {
            const ULONGLONG stepStart = GetTickCount64();
            const Vector3 at{x, y, step.height};
            for (;;) {
                if (!usable(e)) return false;
                place(e, at);
                STREAMING::REQUEST_COLLISION_AT_COORD(at);
                if (step.height > 60.0f) STREAMING::REQUEST_COLLISION_AT_COORD(Vector3{x, y, 20.0f});
                have = groundAt(x, y, &z);
                if (have || GetTickCount64() - stepStart >= step.ms || spent() >= kSearchMs) break;
                WAIT(0);
            }
            if (have || spent() >= kSearchMs) break;
        }
    }
    if (!have) return false;

    const float up = lift(e);
    const ULONGLONG settleStart = GetTickCount64();
    ULONGLONG sameSince = settleStart;
    for (;;) {
        if (!usable(e)) return false;
        place(e, Vector3{x, y, z + up});
        STREAMING::REQUEST_COLLISION_AT_COORD(Vector3{x, y, z});
        float again = 0.0f;
        const ULONGLONG now = GetTickCount64();
        if (groundAt(x, y, &again) && std::fabs(again - z) > 0.3f) {
            z = again;  // more detail came in: a hilltop, a roof
            sameSince = now;
        }
        if (now - sameSince >= kSettleMinMs && (collisionLoaded(e) || now - settleStart >= 600)) break;
        if (now - settleStart >= kSettleMaxMs) break;
        WAIT(0);
    }
    *ground = z;
    return true;
}

inline void startWatch(const Entity& e, const Vector3& at, float floor, const Vector3& home, float homeHeading, bool keepFrozen) {
    g_watch = Watch{true, e, at, floor, home, homeHeading, keepFrozen, GetTickCount64() + kWatchMs, 0};
}

// Moves `e` to `to` and lands it. `seekGround`: `to.z` isn't known, find it.
// `heading` in radians, or null to leave it. `keepFrozen`: something else
// (the freecam) had it frozen and still needs that.
inline Result land(const Entity& e, const Vector3& to, bool seekGround, const float* heading, bool keepFrozen) {
    Result out;
    g_watch.on = false;
    if (!usable(e)) {
        out.message = "the player can't be moved right now";
        return out;
    }
    const Vector3 home = ENTITY::GET_ENTITY_COORDS(e, FALSE);
    const float homeHeading = ENTITY::GET_ENTITY_HEADING(e);

    if (!seekGround) {
        const bool loaded = holdUntilLoaded(e, to, heading, kExactMinMs, kExactMaxMs);
        release(e, keepFrozen);
        startWatch(e, to, to.z - 8.0f, home, homeHeading, keepFrozen);
        out.ok = true;
        out.at = to;
        out.message = loaded ? "teleported" : "teleported (the ground there was still loading)";
        return out;
    }

    float ground = 0.0f;
    float water = 0.0f;
    if (!findGround(e, to.x, to.y, &ground)) {
        if (!usable(e)) {
            release(e, keepFrozen);
            out.message = "the player can't be moved right now";
            return out;
        }
        if (!waterAt(to.x, to.y, -30.0f, &water)) {
            holdUntilLoaded(e, home, &homeHeading, kExactMinMs, kExactMaxMs);
            release(e, keepFrozen);
            out.message = "the ground there didn't load, so you're back where you were";
            return out;
        }
        ground = -30.0f;
        out.water = true;
    } else if (waterAt(to.x, to.y, ground, &water)) {
        out.water = true;
    } else if (ground < -0.5f) {
        out.water = true;  // the sea bed with no water reported: sea level
        water = 0.0f;
    }
    const float up = out.water && ENTITY::IS_ENTITY_A_PED(e) ? 0.5f : lift(e);
    out.at = Vector3{to.x, to.y, (out.water ? water : ground) + up};
    place(e, out.at);
    if (heading) ENTITY::SET_ENTITY_HEADING(e, *heading);
    release(e, keepFrozen);
    startWatch(e, out.at, out.water ? std::min(ground, water) - 10.0f : ground - 4.0f, home, homeHeading, keepFrozen);
    out.ok = true;
    out.message = out.water ? "teleported (in the water)" : "teleported";
    return out;
}

// Each frame on the command fiber, for the moment after a landing. True when
// it had to give up and take them back.
inline bool watch() {
    if (!g_watch.on) return false;
    if (GetTickCount64() > g_watch.until || !usable(g_watch.e)) {
        g_watch.on = false;
        return false;
    }
    if (ENTITY::GET_ENTITY_COORDS(g_watch.e, FALSE).z >= g_watch.floor) return false;
    if (g_watch.rescues < 2) {
        holdUntilLoaded(g_watch.e, g_watch.at, nullptr, 500, kExactMaxMs);
        release(g_watch.e, g_watch.keepFrozen);
        ++g_watch.rescues;
        g_watch.until = GetTickCount64() + kWatchMs;
        return false;
    }
    g_watch.on = false;
    holdUntilLoaded(g_watch.e, g_watch.home, &g_watch.homeHeading, kExactMinMs, kExactMaxMs);
    release(g_watch.e, g_watch.keepFrozen);
    return true;
}

}  // namespace landing
