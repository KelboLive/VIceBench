// Drawing for the in-game HUD, on top of ViceHook's overlay calls.
//
// Everything is placed in units of a 900-unit-high screen, so the HUD keeps
// its proportions at any resolution and shape. ViceHook draws flat rectangles,
// text and pictures; rounded shapes, icons and fades are PNGs the app puts in
// the vicebench-hud folder beside the plugin (tools/hud-assets makes them).
#pragma once

#include "main.h"

#include <algorithm>
#include <cmath>
#include <map>
#include <string>

namespace draw {

constexpr float kHigh = 900.0f;

constexpr uint32_t kWhite = 0xFFFFFFFFu, kText = 0xDED6EAFFu, kSoft = 0xC9C0D8FFu, kTeal = 0x4FE8D3FFu, kAmber = 0xFFC65CFFu,
                   kGood = 0x6FE7ABFFu, kInk = 0x0A0712FFu;

inline std::string g_folder;     // the HUD's own folder, UTF-8, with a slash at the end
inline float g_wide = 1600.0f;   // the screen's width in units
inline float g_alpha = 1.0f;     // fades everything, while the menu opens

// ViceHook's newer calls, looked up so the plugin still loads under older ones.
struct Extras {
    int (*createFont)(const char*, int, BOOL) = nullptr;
    void (*textFont)(const char*, float, float, float, uint32_t, int, int) = nullptr;
    float (*widthFont)(const char*, float, int) = nullptr;
    float (*width)(const char*, float) = nullptr;
    void (*imagePart)(int, float, float, float, float, float, float, float, float, float) = nullptr;
    int medium = -1, bold = -1;
    bool looked = false;
};
inline Extras g_extras;

template <typename F>
void look(F& out, const char* name) {
    out = reinterpret_cast<F>(reinterpret_cast<void*>(GetProcAddress(GetModuleHandleW(L"ViceHook.dll"), name)));
}

inline Extras& extras() {
    if (g_extras.looked) return g_extras;
    g_extras.looked = true;
    look(g_extras.width, "getTextWidth");
    look(g_extras.createFont, "createFont");
    look(g_extras.textFont, "drawTextFont");
    look(g_extras.widthFont, "getTextWidthFont");
    look(g_extras.imagePart, "drawImagePart");
    return g_extras;
}

// The HUD's typeface, once the app has put it there. Without it (or under a
// ViceHook that can't load one) text is ViceHook's own Segoe UI.
inline void loadFonts() {
    Extras& x = extras();
    if (!x.createFont || !x.textFont || !x.widthFont) return;
    if (x.medium < 0) x.medium = x.createFont((g_folder + "font-medium.ttf").c_str(), 500, FALSE);
    if (x.bold < 0) x.bold = x.createFont((g_folder + "font-bold.ttf").c_str(), 700, FALSE);
}

inline float X(float units) { return units / g_wide; }
inline float Y(float units) { return units / kHigh; }

inline uint32_t faded(uint32_t color) {
    return (color & 0xFFFFFF00u) | static_cast<uint32_t>(std::lround((color & 0xFFu) * std::clamp(g_alpha, 0.0f, 1.0f)));
}

inline int texture(const std::string& name) {
    static std::map<std::string, int> known;
    static std::map<std::string, ULONGLONG> missed;
    const auto it = known.find(name);
    if (it != known.end()) return it->second;
    ULONGLONG& last = missed[name];
    const ULONGLONG now = GetTickCount64();
    if (last != 0 && now - last < 2000) return -1;  // not there yet: the app may still be writing it
    last = now;
    const int id = createTexture((g_folder + name + (name == "map" ? ".jpg" : ".png")).c_str());
    if (id >= 0) known[name] = id;
    return id;
}
inline bool ready() { return texture("row") >= 0; }

inline void picture(const std::string& name, float x, float y, float w, float h, float opacity = 1.0f) {
    const int id = texture(name);
    if (id >= 0) drawImage(id, X(x), Y(y), X(w), Y(h), opacity * std::clamp(g_alpha, 0.0f, 1.0f));
}

enum class Weight { Medium, Bold };
enum Align { kLeft = 0, kCentre = 1, kRight = 2 };

inline int fontFor(Weight weight) { return weight == Weight::Bold ? extras().bold : extras().medium; }

inline float width(const std::string& text, float size, Weight weight = Weight::Medium) {
    static std::map<std::string, float> cache;
    const std::string key = std::to_string(static_cast<int>(size * 10)) + (weight == Weight::Bold ? "b" : "m") + text;
    static float wide = 0.0f;
    if (cache.size() > 3000 || wide != g_wide) cache.clear();
    wide = g_wide;
    const auto it = cache.find(key);
    if (it != cache.end()) return it->second;
    const Extras& x = extras();
    const int font = fontFor(weight);
    float w = 0.0f;
    if (font >= 0) w = x.widthFont(text.c_str(), Y(size), font);
    else if (x.width) w = x.width(text.c_str(), Y(size));
    if (w <= 0.0f) return static_cast<float>(text.size()) * size * 0.52f;  // no window yet, or an old ViceHook
    return cache[key] = w * g_wide;
}

// `middle` is where the middle of the capital letters goes.
inline void text(const std::string& s, float x, float middle, float size, uint32_t color, Weight weight = Weight::Medium, int align = kLeft) {
    color = faded(color);
    if (s.empty() || (color & 0xFF) == 0) return;
    const int font = fontFor(weight);
    // A line's top to the middle of its capitals, from each font's metrics.
    const float top = Y(middle) - Y(size) * (font >= 0 ? 0.706f : 0.74f);
    if (font >= 0) extras().textFont(s.c_str(), X(x), top, Y(size), color, align, font);
    else drawText(s.c_str(), X(x), top, Y(size), color, align);
}

// The text, shortened with an ellipsis to fit `most` units.
inline std::string fit(const std::string& s, float most, float size, Weight weight = Weight::Medium) {
    if (width(s, size, weight) <= most) return s;
    size_t low = 0, high = s.size();
    const auto cut = [&s](size_t n) {
        while (n > 0 && (static_cast<unsigned char>(s[n]) & 0xC0) == 0x80) --n;  // never through a character
        while (n > 0 && s[n - 1] == ' ') --n;
        return s.substr(0, n) + "\xE2\x80\xA6";
    };
    while (low + 1 < high) {
        const size_t mid = (low + high) / 2;
        (width(cut(mid), size, weight) <= most ? low : high) = mid;
    }
    return cut(low);
}

// A key's name in a rounded cap, then what it does. Returns where it ended.
inline float key(const std::string& name, const std::string& does, float x, float middle) {
    const float w = std::max(34.0f, width(name, 14, Weight::Bold) + 22.0f);
    picture(w < 54 ? "key-1" : w < 78 ? "key-2" : "key-3", x, middle - 16, w, 32);
    text(name, x + w / 2, middle, 14, kWhite, Weight::Bold, kCentre);
    text(does, x + w + 10, middle, 16, 0xE2DBEEFFu);
    return x + w + 10 + width(does, 16) + 26;
}

// How wide the game's window is, in units, from its real shape.
inline void measureScreen() {
    static ULONGLONG next = 0;
    const ULONGLONG now = GetTickCount64();
    if (now < next) return;
    next = now + 500;
    HWND window = GetForegroundWindow();
    DWORD process = 0;
    GetWindowThreadProcessId(window, &process);
    RECT r{};
    if (process != GetCurrentProcessId() || !GetClientRect(window, &r) || r.bottom <= 0) return;  // behind another window: as it was
    g_wide = std::clamp(kHigh * static_cast<float>(r.right) / static_cast<float>(r.bottom), 1100.0f, 3400.0f);
}

}  // namespace draw
