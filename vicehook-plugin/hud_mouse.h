// The mouse, while the in-game menu is open.
//
// Layers hold the mouse for looking around: the pointer is hidden, and often
// pinned to the middle of the window. Each has its own way of letting go of it,
// or none, so the menu doesn't ask. It takes the mouse before the game does,
// with a low-level hook: moves, clicks and the wheel stay with the menu, which
// also keeps the camera still, and the menu moves a pointer of its own. A layer
// that shows the pointer keeps it, and the menu goes by that one.
//
// Only while the menu is open. The hook has a thread of its own, since Windows
// drops one that doesn't answer in time, and that ends with the menu.
//
// How a pinned pointer's moves are told apart is ViceHook's (src/input.cpp, MIT
// License, Copyright (c) 2026 Ethan Aldrich), which does the same from 1.0 on
// and was checked under larp. Kerosene brings an older one.
#pragma once

#include "main.h"

#include <algorithm>
#include <atomic>
#include <cstdint>

namespace mouse {

struct Frame {
    bool on = false;            // there is a pointer to use
    bool draw = false;          // and nobody else shows it
    float x = 0, y = 0;         // where, as shares of the window
    bool moved = false, click = false, back = false;
    bool down = false;          // the left button is held
    int wheel = 0;              // notches, away from the player positive
};

// For flying a camera: how far the mouse went, in pixels, since last asked.
struct Look {
    float dx = 0, dy = 0;
    int wheel = 0;
};

#ifdef _WIN32
inline std::atomic<bool> g_open{false};     // the menu is, or a camera is flown
inline std::atomic<bool> g_look{false};     // the second: only how far it goes counts
inline std::atomic<bool> g_running{false};  // the hook's thread is
inline std::atomic<bool> g_used{false};     // touched since the menu opened
inline std::atomic<int> g_clicks{0}, g_backs{0}, g_wheel{0};
inline std::atomic<bool> g_down{false};
inline std::atomic<LONG> g_dx{0}, g_dy{0};  // moves kept from the game, not yet read
inline std::atomic<ULONGLONG> g_asked{0};   // when the menu last read any of it
inline uint32_t g_ate = 0;                  // the buttons whose press the menu had: it gets their release too

// The menu is gone without closing, with its plugin or in a game that hangs.
constexpr ULONGLONG kForgotten = 1000;

inline HWND gameWindow() {
    const HWND window = GetForegroundWindow();
    DWORD process = 0;
    if (window) GetWindowThreadProcessId(window, &process);
    return process == GetCurrentProcessId() ? window : nullptr;
}

// The layer has it: pinned to a box of a few pixels, or hidden.
inline bool held() {
    RECT r;
    CURSORINFO info{};
    info.cbSize = sizeof info;
    return (GetClipCursor(&r) && r.right - r.left <= 4 && r.bottom - r.top <= 4) ||
           (GetCursorInfo(&info) && !(info.flags & CURSOR_SHOWING));
}

inline bool inside(HWND window, POINT at) {
    RECT r;
    return ScreenToClient(window, &at) && GetClientRect(window, &r) && PtInRect(&r, at);
}

inline LRESULT CALLBACK procedure(int code, WPARAM message, LPARAM l) {
    const auto pass = [&] { return CallNextHookEx(nullptr, code, message, l); };
    if (code != HC_ACTION) return pass();
    const auto& event = *reinterpret_cast<const MSLLHOOKSTRUCT*>(l);
    uint32_t button = 0;
    bool press = false;
    switch (message) {
    case WM_LBUTTONDOWN: press = true; [[fallthrough]];
    case WM_LBUTTONUP: button = 1; break;
    case WM_RBUTTONDOWN: press = true; [[fallthrough]];
    case WM_RBUTTONUP: button = 2; break;
    case WM_MBUTTONDOWN: press = true; [[fallthrough]];
    case WM_MBUTTONUP: button = 4; break;
    default: break;
    }
    if (button && !press) {
        if (button == 1) g_down = false;
        if (!(g_ate & button)) return pass();
        g_ate &= ~button;
        return 1;
    }
    const HWND window = g_open.load() ? gameWindow() : nullptr;
    if (!window) return pass();
    const bool theirs = held() || g_look.load();
    if (message == WM_MOUSEMOVE) {
        // A pinned pointer stays where it is: the event says where it would
        // have gone, so the step is from where it is.
        POINT now;
        if (!GetCursorPos(&now) || (event.pt.x == now.x && event.pt.y == now.y)) return theirs ? 1 : pass();
        g_used = true;
        if (!theirs) return pass();
        g_dx += event.pt.x - now.x;
        g_dy += event.pt.y - now.y;
        return 1;
    }
    // On the title bar or beside the window it's for Windows.
    if (!theirs && !inside(window, event.pt)) return pass();
    if (message == WM_MOUSEWHEEL) {
        g_used = true;
        g_wheel += static_cast<short>(HIWORD(event.mouseData));
        return 1;
    }
    if (!press) return pass();
    g_used = true;
    g_ate |= button;
    if (button == 1) g_down = true, ++g_clicks;
    if (button == 2) ++g_backs;
    return 1;
}

inline DWORD WINAPI hookThread(void*) {
    // Keeps the plugin's code in place for as long as this runs in it.
    HMODULE self = nullptr;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, reinterpret_cast<LPCWSTR>(&procedure), &self);
    // Windows takes a hook's module by its file and loads that. ViceHook runs a
    // copy of this plugin and says it's the installed file, so naming the plugin
    // here loaded a second one. This kind of hook only needs some loaded module.
    if (const HHOOK hook = SetWindowsHookExW(WH_MOUSE_LL, procedure, GetModuleHandleW(L"user32.dll"), 0)) {
        SetTimer(nullptr, 0, 50, nullptr);
        g_ate = 0;
        ULONGLONG closed = 0;
        MSG message;
        while (GetMessageW(&message, nullptr, 0, 0) > 0) {
            const ULONGLONG now = GetTickCount64();
            if (g_open.load() && now - g_asked.load() < kForgotten) {
                closed = 0;
                continue;
            }
            // A click that closed the menu is let go of afterwards.
            if (!closed) closed = now;
            if (g_ate == 0 || now - closed > 2000) break;
        }
        UnhookWindowsHookEx(hook);
    }
    g_running = false;
    if (self) FreeLibraryAndExitThread(self, 0);
    return 0;
}

inline void start() {
    static ULONGLONG tried = 0;  // Windows can say no; not to be asked every frame
    const ULONGLONG now = GetTickCount64();
    if (now - tried < 200 || g_running.exchange(true)) return;
    tried = now;
    const HANDLE thread = CreateThread(nullptr, 0, hookThread, nullptr, 0, nullptr);
    if (thread) CloseHandle(thread);
    else g_running = false;
}

inline void open(bool toLook = false) {
    if (g_open.load() && g_look.load() == toLook) return;
    g_clicks = g_backs = g_wheel = 0;
    g_dx = g_dy = 0;
    g_down = g_used = false;
    g_asked = GetTickCount64();
    g_look = toLook;
    g_open = true;
    start();
}

inline void close() { g_open = false; }
// Only if it's a camera that has it, and not the menu.
inline void stopLooking() {
    if (g_look.load()) close();
}
inline bool focused() { return gameWindow() != nullptr; }
// The plugin is about to be unloaded while the game goes on.
inline void detach() { g_open = false; }

inline Frame read() {
    static float x = 0.5f, y = 0.5f, lastX = 0, lastY = 0;
    Frame f;
    if (!g_open.load() || g_look.load()) return x = y = 0.5f, f;
    g_asked = GetTickCount64();
    // One that was just ending when the menu opened again, or was refused.
    if (!g_running.load()) start();
    const HWND window = gameWindow();
    RECT r;
    // Until it's touched the menu is for the keys or the controller.
    if (!window || !g_used.load() || !GetClientRect(window, &r) || r.right <= 0 || r.bottom <= 0) return f;
    const float wide = static_cast<float>(r.right), high = static_cast<float>(r.bottom);
    f.on = true;
    f.draw = held();
    POINT p;
    if (!f.draw && GetCursorPos(&p) && ScreenToClient(window, &p)) {
        x = static_cast<float>(p.x) / wide;
        y = static_cast<float>(p.y) / high;
        g_dx = g_dy = 0;
    } else {
        x = std::clamp(x + static_cast<float>(g_dx.exchange(0)) / wide, 0.0f, 1.0f);
        y = std::clamp(y + static_cast<float>(g_dy.exchange(0)) / high, 0.0f, 1.0f);
    }
    f.x = x;
    f.y = y;
    f.moved = f.x != lastX || f.y != lastY;
    lastX = f.x;
    lastY = f.y;
    f.click = g_clicks.exchange(0) > 0;
    f.down = g_down.load();
    f.back = g_backs.exchange(0) > 0;
    f.wheel = g_wheel.load() / WHEEL_DELTA;
    g_wheel -= f.wheel * WHEEL_DELTA;
    return f;
}
inline Look look() {
    Look out;
    if (!g_open.load() || !g_look.load()) return out;
    g_asked = GetTickCount64();
    if (!g_running.load()) start();
    out.dx = static_cast<float>(g_dx.exchange(0));
    out.dy = static_cast<float>(g_dy.exchange(0));
    out.wheel = g_wheel.load() / WHEEL_DELTA;
    g_wheel -= out.wheel * WHEEL_DELTA;
    return out;
}
#else  // the tests, which have no window
inline Frame g_next;
inline bool g_isOpen = false;
inline Look g_nextLook;
inline bool g_looks = false;
inline void open(bool toLook = false) { g_isOpen = !toLook, g_looks = toLook; }
inline void close() { g_isOpen = g_looks = false; }
inline void stopLooking() { g_looks = false; }
inline bool focused() { return true; }
inline Look look() {
    const Look l = g_looks ? g_nextLook : Look{};
    g_nextLook = {};
    return l;
}
inline void detach() {}
inline Frame read() {
    const Frame f = g_isOpen ? g_next : Frame{};
    g_next.moved = g_next.click = g_next.back = false;
    g_next.wheel = 0;
    return f;
}
#endif

}  // namespace mouse
