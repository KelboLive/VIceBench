// What's on the road in front of a car the game drives. Its driver goes round
// traffic by himself, but at speed he sees a slow truck too late. This says how
// fast he may go and still not touch it.
//
// The list of vehicles around the player is the game's own answer to
// GET_PED_NEARBY_VEHICLES, read the way Kerosene does (src/game.cpp, MIT
// License, Copyright (c) 2026 ACDevkit and the Kerosene contributors), which
// was checked in game. An answer that can't be read is no traffic.
#pragma once

#include "main.h"
#include "natives.h"

#include <algorithm>
#include <cmath>

namespace traffic {

constexpr float kFree = 1e9f;        // nothing in the way
constexpr float kLane = 2.2f;        // metres to either side that count as in front
constexpr float kLengths = 6.0f;     // between two vehicles' middles when they touch
constexpr float kBrakes = 5.0f;      // metres a second, every second: what a car does without skidding
constexpr float kOvertaking = 2.0f;  // this much faster than the one in front, to get past it; too close, this much slower

inline bool readable(uint64_t at, size_t size) {
    if (at < 0x10000 || at + size < at) return false;
#ifdef _WIN32
    MEMORY_BASIC_INFORMATION page;
    for (uint64_t q = at & ~0xFFFull; q < at + size; q += 0x1000) {
        if (!VirtualQuery(reinterpret_cast<void*>(q), &page, sizeof page) || page.State != MEM_COMMIT ||
            (page.Protect & (PAGE_GUARD | PAGE_NOACCESS)) || !(page.Protect & 0xEE)) {
            return false;
        }
    }
#endif
    return true;
}

template <typename Each>
void around(const Entity& player, Each each) {
    if (!nativeExists(0x05DEF27D30079634ull)) return;
    alignas(16) uint64_t answer[8] = {};
    PED::GET_PED_NEARBY_VEHICLES(player, reinterpret_cast<Any>(answer));
    const uint64_t list = answer[0];
    if (!readable(list, 0x30)) return;
    const uint64_t* cells = reinterpret_cast<const uint64_t*>(list);
    const uint64_t count = cells[2];
    if (count == 0 || count > 512 || !readable(list + 0x28, static_cast<size_t>(count) * 16)) return;
    for (uint64_t i = 0; i < count; ++i) {
        Entity one;
        one.a = cells[5 + i * 2];
        one.b = cells[6 + i * 2];
        if (one.valid() && ENTITY::DOES_ENTITY_EXIST(one) && ENTITY::IS_ENTITY_A_VEHICLE(one)) each(one);
    }
}

// The fastest `car` can go now and still slow down in time. `kFree` with
// nothing in the way.
inline float allowed(const Entity& player, const Entity& car, float speed) {
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(car, FALSE);
    const float heading = ENTITY::GET_ENTITY_HEADING(car);
    const float x = -std::sin(heading), y = std::cos(heading);
    const float sight = std::clamp(speed * 3.5f, 25.0f, 110.0f);
    float fastest = kFree;
    around(player, [&](const Entity& other) {
        if (other == car) return;
        const Vector3 there = ENTITY::GET_ENTITY_COORDS(other, FALSE);
        const float dx = there.x - at.x, dy = there.y - at.y;
        const float ahead = dx * x + dy * y, aside = std::fabs(dx * y - dy * x);
        // A bridge above, or the lane beside this one.
        if (ahead < 2.0f || ahead > sight || aside > kLane || std::fabs(there.z - at.z) > 4.0f) return;
        const float its = ENTITY::GET_ENTITY_HEADING(other);
        const float along = ENTITY::GET_ENTITY_SPEED(other) * (-std::sin(its) * x + std::cos(its) * y);
        // Coming this way, and still far off: most likely round a bend, in its own lane.
        if (along < -2.0f && ahead > 30.0f) return;
        const float room = std::max(0.0f, ahead - kLengths - 0.3f * speed);
        const float pace = std::max(0.0f, along + (room > 3.0f ? kOvertaking : room > 0.0f ? 0.0f : -kOvertaking));
        fastest = std::min(fastest, std::sqrt(pace * pace + 2.0f * kBrakes * room));
    });
    return fastest;
}

}  // namespace traffic
