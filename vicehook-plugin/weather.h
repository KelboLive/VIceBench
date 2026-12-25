// Setting the weather, and keeping it.
//
// How the game takes SET_WEATHER_TYPE(hash, now, persist, over time, seconds,
// clouds, -) was read from its own handler by Kerosene's authors
// (research/weather/NOTES.md there, MIT License, Copyright (c) 2026 ACDevkit
// and the Kerosene contributors), and this follows their weather.cpp:
//   - both of the first two have to be on. "Now" alone is ignored for every
//     weather outside the current cycle, which is every am_ one. With both, the
//     game's weather cycle stops until it's let go of.
//   - _SET_WEATHER_TYPE_FROZEN makes the game skip its weather update. This
//     plugin used to do that in the same breath, so what it had just asked for
//     never got to show, and neither did anything asked for after it. It isn't
//     needed: the cycle has stopped already, and a weather a mission or a
//     script puts in its place is changed back here.
#pragma once

#include "main.h"
#include "natives.h"

#include <cstdint>
#include <string>

namespace weather {

// The game's own hash of a name, without asking it: it doesn't depend on a
// native that takes text.
constexpr uint32_t joaat(const char* text) {
    uint32_t h = 0;
    for (; *text; ++text) {
        const char c = *text;
        h += static_cast<uint8_t>(c >= 'A' && c <= 'Z' ? c + 32 : c);
        h += h << 10;
        h ^= h >> 6;
    }
    h += h << 3;
    h ^= h >> 11;
    return h + (h << 15);
}
static_assert(joaat("BLIP_STYLE_WAYPOINT") == 0x85C4987Bu);  // one the ViceHook SDK gives

struct State {
    uint32_t want = 0;   // what was asked for, 0 for the game's own
    uint32_t seen = 0;   // what the game calls it: some names stand for another
    uint32_t before = 0;
    uint32_t own = 0;    // the game's own weather, to give back
    bool hold = false;
    ULONGLONG setAt = 0, next = 0;
};
inline State g;

struct Shown {
    uint32_t from = 0, to = 0;  // the same once a change is through
};
inline Shown shown() {
    return {static_cast<uint32_t>(MISC::GET_PREV_WEATHER_TYPE_HASH_NAME()), static_cast<uint32_t>(MISC::GET_NEXT_WEATHER_TYPE_HASH_NAME())};
}
// What the game is made to keep, 0 when its cycle runs.
inline uint32_t forced() {
    if (!nativeExists(0x0A2C87B322A9F541ull)) return 0;
    alignas(16) uint32_t kept[4] = {}, other[4] = {};
    MISC::_GET_FORCED_WEATHER(reinterpret_cast<Any>(kept), reinterpret_cast<Any>(other));
    return kept[0];
}

inline void ask(bool clouds) {
    MISC::_SET_WEATHER_TYPE_FROZEN(FALSE);  // left on by an older version, or another mod
    MISC::SET_WEATHER_TYPE(g.want, TRUE, TRUE, FALSE, 0.0f, clouds ? 2 : 0, FALSE);
}

// `hold` puts it back when something else changes it.
inline void set(const std::string& name, bool hold) {
    const Shown now = shown();
    if (g.want == 0) g.own = now.to;
    g.before = now.to;
    g.want = joaat(name.c_str());
    g.seen = 0;
    g.hold = hold;
    g.setAt = GetTickCount64();
    g.next = g.setAt + 500;
    ask(true);
}

// Back to the game's own weather and its cycle.
inline void release() {
    if (g.want == 0) return;
    g.want = 0;
    MISC::_SET_WEATHER_TYPE_FROZEN(FALSE);
    MISC::CLEAR_OVERRIDE_WEATHER();
    MISC::CLEAR_WEATHER_TYPE_PERSIST();
    // One from outside the cycle stays put after that. Going to one that's in
    // it, the cycle's way, ends it.
    if (forced() && g.own) MISC::SET_WEATHER_TYPE(g.own, TRUE, FALSE, FALSE, 0.0f, 0, FALSE);
}

// Whether the game has what was asked for.
inline bool taken() {
    const Shown now = shown();
    if (now.to == g.want || (g.seen != 0 && now.to == g.seen)) return true;
    const uint32_t kept = forced();
    // Under another name, for the ones that stand for another weather.
    return kept == g.want || (now.from == now.to && (now.to != g.before || kept == now.to));
}

// Once a frame. True, once, when the game didn't take it.
inline bool tick() {
    const ULONGLONG now = GetTickCount64();
    if (g.want == 0 || now < g.next) return false;
    g.next = now + 500;
    const Shown is = shown();
    if (g.seen == 0) {
        if (!taken()) {
            // Something may have been in the way for a moment, a loading
            // screen or a cutscene.
            if (now - g.setAt < 3000) return ask(true), false;
            g.want = 0;
            return true;
        }
        if (is.from == is.to) g.seen = is.to;
        return false;
    }
    if (g.hold && (is.from != g.seen || is.to != g.seen)) ask(false);
    return false;
}

}  // namespace weather
