// The mouse, while the in-game menu is open.
//
// larp and the layers made from it hold the mouse for looking around: the pointer is clipped to
// one pixel in the middle of the window and hidden. They have a key for letting
// it go (F6), and so the menu uses that: it sends the window an F6 when it
// opens and another when it closes. While the menu is open the clicks and the
// wheel are taken out before the game sees them, since a click is also how the
// layer takes the mouse back. How other layers hold it isn't known, and F6 is
// something else there (Kerosene's menu, under darner), so with those the menu
// is for the keys and the controller only.
//
// Standing in front of the window's own procedure, the way to do that so a
// reload of the plugin leaves nothing dangling (a few bytes of code that outlive
// it and pass everything on), and how the layers hold the mouse are Kerosene's
// (src/spooner.cpp, MIT License, Copyright (c) 2026 ACDevkit and the Kerosene
// contributors), whose Spooner was checked in game.
#pragma once

#include "main.h"

#include <atomic>
#include <cstdint>
#include <cstring>

namespace mouse {

struct Frame {
    bool on = false;            // there is a pointer to use
    float x = 0, y = 0;         // where, as shares of the window
    bool moved = false, click = false, back = false;
    bool down = false;          // the left button is held
    int wheel = 0;              // notches, away from the player positive
};

#ifdef _WIN32
inline std::atomic<bool> g_open{false};
inline std::atomic<int> g_clicks{0}, g_backs{0}, g_wheel{0};
inline std::atomic<bool> g_down{false};
inline std::atomic<bool> g_letGo{false};  // it was us who had the layer let go

struct Forwarder {
    volatile uint64_t fn;     // our procedure, or 0 to pass everything on
    uint64_t orig;            // the procedure this stands in front of
    uint64_t callWindowProc;  // user32!CallWindowProcW
    uint64_t pad;
    uint8_t code[96];
};
inline Forwarder* g_forwarder = nullptr;
inline const wchar_t* const kProp = L"VIceBench.Menu.WndProcForwarder.1";

inline UINT holdMessage() {
    static const UINT message = RegisterWindowMessageW(L"VIceBench.Menu.HoldMouse");
    return message;
}

// Whether the game runs in a layer whose mouse this knows, by its program's name
// as Kerosene tells them (src/ui.cpp, layer()).
inline bool knownLayer() {
    static const bool known = [] {
        wchar_t path[MAX_PATH] = {};
        if (!GetModuleFileNameW(nullptr, path, MAX_PATH)) return false;
        const wchar_t* name = wcsrchr(path, L'\\');
        name = name ? name + 1 : path;
        for (const wchar_t* one : {L"larp", L"vodka", L"minixs", L"bandaid"})
            if (_wcsnicmp(name, one, wcslen(one)) == 0) return true;
        return false;
    }();
    return known;
}

// The layer has it: clipped to a box of a pixel or so.
inline bool held() {
    RECT r;
    return GetClipCursor(&r) && r.right - r.left <= 4 && r.bottom - r.top <= 4;
}

inline LRESULT CALLBACK procedure(HWND window, UINT message, WPARAM w, LPARAM l) {
    static bool ateLeft = false, ateRight = false, ateMiddle = false;
    const auto original = reinterpret_cast<WNDPROC>(g_forwarder->orig);
    const bool open = g_open.load();
    if (message != 0 && message == holdMessage()) {
        // On the window's own thread, where the layer expects its key.
        const bool letGo = w != 0;
        const bool needed = letGo ? held() : g_letGo.load() && !held() && GetForegroundWindow() == window;
        if (needed) {
            CallWindowProcW(original, window, WM_KEYDOWN, VK_F6, 0x00400001);
            CallWindowProcW(original, window, WM_KEYUP, VK_F6, static_cast<LPARAM>(0xC0400001));
        }
        // One that was free already, as with a controller, stays free after.
        g_letGo = letGo && needed && !held();
        return 0;
    }
    switch (message) {
    case WM_LBUTTONDOWN: case WM_LBUTTONDBLCLK:
        if (!open) break;
        ateLeft = true;
        g_down = true;
        ++g_clicks;
        return 0;
    case WM_LBUTTONUP:
        g_down = false;
        if (!ateLeft) break;
        ateLeft = false;
        return 0;
    case WM_RBUTTONDOWN: case WM_RBUTTONDBLCLK:
        if (!open) break;
        ateRight = true;
        ++g_backs;
        return 0;
    case WM_RBUTTONUP:
        if (!ateRight) break;
        ateRight = false;
        return 0;
    case WM_MBUTTONDOWN: case WM_MBUTTONDBLCLK:
        if (!open) break;
        ateMiddle = true;
        return 0;
    case WM_MBUTTONUP:
        if (!ateMiddle) break;
        ateMiddle = false;
        return 0;
    case WM_MOUSEWHEEL:
        if (!open) break;
        g_wheel += static_cast<short>(HIWORD(w));
        return 0;
    case WM_SETCURSOR:
        if (!open || LOWORD(l) != HTCLIENT) break;
        SetCursor(LoadCursorW(nullptr, MAKEINTRESOURCEW(32512)));  // IDC_ARROW
        return TRUE;
    default:
        break;
    }
    return CallWindowProcW(original, window, message, w, l);
}

inline Forwarder* makeForwarder() {
    auto* f = static_cast<Forwarder*>(VirtualAlloc(nullptr, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
    if (!f) return nullptr;
    f->fn = 0;
    f->callWindowProc = reinterpret_cast<uint64_t>(reinterpret_cast<void*>(GetProcAddress(GetModuleHandleW(L"user32.dll"), "CallWindowProcW")));
    uint8_t* p = f->code;
    const auto put = [&p](std::initializer_list<uint8_t> bytes) { for (const uint8_t b : bytes) *p++ = b; };
    const auto address = [&p](const void* a) { std::memcpy(p, &a, 8); p += 8; };
    put({0x48, 0xA1}); address(const_cast<const uint64_t*>(&f->fn));  // mov rax, [fn]
    put({0x48, 0x85, 0xC0, 0x74, 0x02, 0xFF, 0xE0});                  // if it's there, jump to it
    put({0x48, 0x83, 0xEC, 0x38});                                    // sub rsp, 38h
    put({0x4C, 0x89, 0x4C, 0x24, 0x20});                              // mov [rsp+20h], r9 (the fifth argument)
    put({0x4D, 0x89, 0xC1, 0x49, 0x89, 0xD0, 0x48, 0x89, 0xCA});      // the others along by one
    put({0x48, 0xA1}); address(&f->orig);                             // mov rax, [orig]
    put({0x48, 0x89, 0xC1});                                          // mov rcx, rax
    put({0x48, 0xA1}); address(&f->callWindowProc);                   // mov rax, [CallWindowProcW]
    put({0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x38, 0xC3});                  // call it, and back
    FlushInstructionCache(GetCurrentProcess(), f, 4096);
    return f;
}

inline HWND gameWindow() {
    const HWND window = GetForegroundWindow();
    DWORD process = 0;
    if (window) GetWindowThreadProcessId(window, &process);
    return process == GetCurrentProcessId() ? window : nullptr;
}

inline HWND g_window = nullptr;

inline bool attach(HWND window) {
    if (!window) return false;
    if (window != g_window) g_forwarder = static_cast<Forwarder*>(GetPropW(window, kProp));  // from before a reload
    g_window = window;
    if (!g_forwarder) {
        Forwarder* f = makeForwarder();
        if (!f || !f->callWindowProc) return false;
        f->orig = static_cast<uint64_t>(GetWindowLongPtrW(window, GWLP_WNDPROC));
        if (!f->orig) return false;
        const LONG_PTR was = SetWindowLongPtrW(window, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(f->code));
        if (!was) return false;
        f->orig = static_cast<uint64_t>(was);
        SetPropW(window, kProp, f);
        g_forwarder = f;
    }
    InterlockedExchange64(reinterpret_cast<volatile LONG64*>(&g_forwarder->fn), reinterpret_cast<LONG64>(&procedure));
    return true;
}

inline void open() {
    if (g_open.load() || !knownLayer() || !attach(gameWindow())) return;
    g_clicks = g_backs = g_wheel = 0;
    g_down = false;
    g_open = true;
    PostMessageW(g_window, holdMessage(), 1, 0);
}

inline void close() {
    if (!g_open.exchange(false)) return;
    PostMessageW(g_window, holdMessage(), 0, 0);
}

// The plugin is about to be unloaded while the game goes on.
inline void detach() {
    const bool wasOpen = g_open.exchange(false);
    if (!g_forwarder) return;
    if (wasOpen) SendMessageTimeoutW(g_window, holdMessage(), 0, 0, SMTO_ABORTIFHUNG, 200, nullptr);
    InterlockedExchange64(reinterpret_cast<volatile LONG64*>(&g_forwarder->fn), 0);
}

inline Frame read() {
    static float lastX = 0, lastY = 0;
    Frame f;
    if (!g_open.load() || gameWindow() != g_window || held()) return f;
    POINT p;
    RECT r;
    if (!GetCursorPos(&p) || !ScreenToClient(g_window, &p) || !GetClientRect(g_window, &r) || r.right <= 0 || r.bottom <= 0) return f;
    f.on = true;
    f.x = static_cast<float>(p.x) / static_cast<float>(r.right);
    f.y = static_cast<float>(p.y) / static_cast<float>(r.bottom);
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
#else  // the tests, which have no window
inline Frame g_next;
inline bool g_isOpen = false;
inline void open() { g_isOpen = true; }
inline void close() { g_isOpen = false; }
inline void detach() {}
inline Frame read() {
    const Frame f = g_isOpen ? g_next : Frame{};
    g_next.moved = g_next.click = g_next.back = false;
    g_next.wheel = 0;
    return f;
}
#endif

}  // namespace mouse
