// What's on screen while a camera flight's ground is measured. The player is
// taken to every point of it first, which looked like the game going wrong.
// This covers the game and says how far along it is.
//
// The app sends one command for each point, so it stays for a moment after each.
#pragma once

#include "hud_draw.h"
#include "main.h"

#include <algorithm>
#include <string>

namespace curtain {

constexpr ULONGLONG kLongest = 30000;  // one point can take: a command that never ended doesn't keep it
constexpr ULONGLONG kBetween = 2500;   // for the next command, or for the flight
constexpr float kFadeIn = 120, kFadeOut = 300;

struct State {
    ULONGLONG from = 0, until = 0;
    int step = 0, steps = 0;
};
inline State g;

inline bool up() { return GetTickCount64() < g.until + static_cast<ULONGLONG>(kFadeOut); }

inline void measuring(int step, int steps) {
    if (steps < 1) return;
    const ULONGLONG now = GetTickCount64();
    if (now >= g.until) g.from = now;
    g.until = now + kLongest;
    g.steps = steps;
    g.step = std::clamp(step, 1, steps);
}
inline void measured(bool ok) {
    if (up()) g.until = GetTickCount64() + (ok ? kBetween : 0);
}
// The camera flies, or somebody ended it.
inline void lift() { g.until = std::min(g.until, GetTickCount64()); }

inline void tick() {
    if (g.until == 0 || !up()) return;
    const ULONGLONG now = GetTickCount64();
    if (GetAsyncKeyState(VK_F10) & 0x8000) lift();
    const float in = std::clamp(static_cast<float>(now - g.from) / kFadeIn, 0.0f, 1.0f);
    const float out = now <= g.until ? 1.0f : 1.0f - static_cast<float>(now - g.until) / kFadeOut;
    draw::g_alpha = std::clamp(std::min(in, out), 0.0f, 1.0f);
    drawRect(0, 0, 1, 1, draw::faded(0x0D0A18FFu));
    const float middle = draw::g_wide / 2;
    if (draw::ready()) {
        draw::loadFonts();
        draw::measureScreen();
        draw::text("Getting your flight ready", middle, 386, 34, draw::kWhite, draw::Weight::Bold, draw::kCentre);
        draw::text("Measuring the ground, so the camera clears hills and buildings.", middle, 432, 18, draw::kText,
                   draw::Weight::Medium, draw::kCentre);
        const float done = static_cast<float>(g.step) / static_cast<float>(g.steps);
        drawRect(draw::X(middle - 200), draw::Y(474), draw::X(400), draw::Y(4), draw::faded(0xFFFFFF26u));
        drawRect(draw::X(middle - 200), draw::Y(474), draw::X(400 * done), draw::Y(4), draw::faded(draw::kTeal));
        draw::text("Point " + std::to_string(g.step) + " of " + std::to_string(g.steps), middle, 502, 16, draw::kSoft,
                   draw::Weight::Medium, draw::kCentre);
        draw::key("F10", "Stop", middle - 46, 556);
    } else {
        drawText("Getting your flight ready", 0.5f, 0.47f, 0.03f, 0xFFFFFFFFu, 1);
    }
    draw::g_alpha = 1.0f;
}

}  // namespace curtain
