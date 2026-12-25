// Flying the camera by hand, to pick the stops of a camera route.
//
// While a route is being built the camera leaves the player and goes where the
// keys and the mouse take it. The app asks for a stop's position when its key is
// pressed, and gets the camera's: what's on screen is what the stop shows.
//
// The camera itself is freecam.h's, as for playing a route. A preview takes it
// over, and flying goes on from the same view afterwards.
#pragma once

#include "freecam.h"
#include "hud_link.h"
#include "hud_mouse.h"

#include <algorithm>
#include <cmath>

namespace fly {

constexpr float kLook = 0.08f;  // degrees for a pixel of the mouse
constexpr float kSlowest = 0.5f, kFastest = 200.0f, kStart = 12.0f;  // metres a second
constexpr float kShift = 4.0f;

struct State {
    bool wanted = true;   // the player can choose to walk to the spots instead
    bool on = false;      // the camera is being flown right now
    bool away = false;    // the player is being moved: not until that's done
    bool seen = false;    // `view` is where flying left off
    freecam::Pose view;
    Vector3 speed{};      // now, in metres a second
    float pace = kStart;
    ULONGLONG last = 0;
    bool down[256] = {};
};
inline State g;

inline bool active() { return g.on && freecam::active(); }

// Every key change while the game has focus.
inline void onKey(DWORD key, bool isUp) {
    if (key < 256) g.down[key] = !isUp;
}

// Gives the camera back, to the player or to a preview.
inline void leave() {
    if (!g.on) return;
    g.on = false;
    mouse::stopLooking();
    if (!freecam::active()) return;
    g.view = freecam::g.now;
    g.seen = true;
    freecam::stop(PLAYER::PLAYER_PED_ID());
}

// Where the game's own camera is and looks, so nothing jumps. From the player's
// eyes when it can't be told.
inline freecam::Pose here(const Entity& player) {
    freecam::Pose out;
    if (CAM::IS_GAMEPLAY_CAM_RENDERING() && freecam::g_units.known != 0) {
        const float toDegrees = freecam::g_units.known == 2 ? 1.0f / freecam::kDegToRad : 1.0f;
        const Vector3 rot = CAM::GET_GAMEPLAY_CAM_ROT(2);
        out.at = CAM::GET_GAMEPLAY_CAM_COORD();
        out.pitch = rot.x * toDegrees;
        out.yaw = rot.z * toDegrees;
        return out;
    }
    out.at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
    out.at.z += 0.7f;
    out.yaw = ENTITY::GET_ENTITY_HEADING(player) / freecam::kDegToRad;
    return out;
}

inline void move(float seconds) {
    const mouse::Look look = mouse::look();
    freecam::Pose to = freecam::g.now;
    to.yaw = std::remainder(to.yaw - look.dx * kLook, 360.0f);
    to.pitch = std::clamp(to.pitch - look.dy * kLook, -89.0f, 89.0f);
    if (look.wheel != 0) g.pace = std::clamp(g.pace * std::pow(1.25f, static_cast<float>(look.wheel)), kSlowest, kFastest);

    const auto axis = [](int more, int less) { return (g.down[more] ? 1.0f : 0.0f) - (g.down[less] ? 1.0f : 0.0f); };
    const float ahead = axis('W', 'S'), side = axis('D', 'A'), rise = axis('E', 'Q');
    const Vector3 forward = freecam::direction(Vector3{to.pitch, 0.0f, to.yaw}, freecam::kDegToRad);
    const float yaw = to.yaw * freecam::kDegToRad;
    Vector3 want{forward.x * ahead + std::cos(yaw) * side, forward.y * ahead + std::sin(yaw) * side, forward.z * ahead + rise};
    const float length = std::sqrt(want.x * want.x + want.y * want.y + want.z * want.z);
    const float pace = length > 0.01f ? g.pace * (g.down[VK_SHIFT] || g.down[VK_LSHIFT] ? kShift : 1.0f) / length : 0.0f;
    // Quick to start and to stop, without a jolt.
    const float share = 1.0f - std::exp(-seconds / 0.09f);
    g.speed.x += (want.x * pace - g.speed.x) * share;
    g.speed.y += (want.y * pace - g.speed.y) * share;
    g.speed.z += (want.z * pace - g.speed.z) * share;
    to.at.x += g.speed.x * seconds;
    to.at.y += g.speed.y * seconds;
    to.at.z += g.speed.z * seconds;
    freecam::go(to, 0, true);
}

// Once a frame, on the drawing fiber, before the camera's own.
inline void tick(bool menuOpen) {
    const ULONGLONG now = GetTickCount64();
    const float seconds = static_cast<float>(std::min<ULONGLONG>(now - g.last, 100)) / 1000.0f;
    g.last = now;
    const hudlink::State& app = hudlink::g_state;
    const bool building = app.alive && app.pending == hudlink::Pending::Route;
    if (!building) g.seen = false, g.wanted = true;
    if (g.on && !freecam::active()) {
        // F10, the way out of any camera.
        g.on = g.wanted = false;
        mouse::stopLooking();
    }
    if (!building || !g.wanted || g.away || app.playing || app.hidden || app.recording) return leave();
    if (!g.on) {
        if (freecam::active()) return;  // a preview has it
        const Entity player = PLAYER::PLAYER_PED_ID();
        std::string why;
        if (!player.valid()) return;
        if (!freecam::start(player, g.seen ? g.view : here(player), freecam::kEase, why)) {
            g.wanted = false;  // on foot, then
            return;
        }
        g.on = true;
        g.speed = {};
    }
    // Let go of somewhere else, where nobody says so.
    if (!mouse::focused()) std::fill(std::begin(g.down), std::end(g.down), false);
    if (menuOpen) {  // the menu has the keys and the mouse
        g.speed = {};
        return;
    }
    mouse::open(true);
    move(seconds);
    blockGameInput(VH_BLOCK_KEYBOARD | VH_BLOCK_PAD_NAV);
}

}  // namespace fly
