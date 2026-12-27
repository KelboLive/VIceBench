#include "host.h"

#include <ucontext.h>
#include <unistd.h>

#include <cmath>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <memory>
#include <sstream>

#include "main.h"

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID reserved);

namespace host {
namespace {
World g;
std::string g_folder;
std::vector<KeyboardHandler> g_handlers;

struct Fiber {
    ucontext_t context{};
    std::vector<char> stack = std::vector<char>(1 << 20);
    void (*main)() = nullptr;
    ULONGLONG wake = 0;
};
std::vector<std::unique_ptr<Fiber>> g_fibers;
Fiber* g_current = nullptr;
ucontext_t g_scheduler;

// Ground loads around whoever is held near its height, after a while.
struct Loading {
    float x = 1e9f, y = 1e9f;
    ULONGLONG since = 0;
} g_loading;

Body& mover() { return g.inCar ? g.car : g.player; }

bool groundLoaded(float x, float y, float* z) {
    float ground = 0;
    if (!g.ground(x, y, &ground)) return false;
    const Body& m = mover();
    const bool near = std::hypot(m.at.x - x, m.at.y - y) < 200 && std::fabs(m.at.z - ground) < g.loadRadius;
    if (!near) {
        g_loading.since = 0;
        return false;
    }
    if (std::hypot(g_loading.x - m.at.x, g_loading.y - m.at.y) > 50 || g_loading.since == 0) g_loading = {m.at.x, m.at.y, g.now};
    if (g.now - g_loading.since < g.loadMs) return false;
    *z = ground;
    return true;
}

void physics(float dt) {
    for (Body* b : {&g.player, &g.car}) {
        if (b->frozen || (b == &g.player && g.inCar)) continue;
        float ground = 0;
        const bool solid = !g.leaky && g.ground(b->at.x, b->at.y, &ground);
        const float rest = ground + (b->vehicle ? 0.5f : 1.0f);
        if (solid && b->at.z >= rest - 0.6f) b->at.z = std::max(rest, b->at.z - 20 * dt);
        else b->at.z -= 20 * dt;  // nothing under them: falling
    }
    for (Body& other : g.others) {
        other.at.x -= std::sin(other.heading) * other.speed * dt;
        other.at.y += std::cos(other.heading) * other.speed * dt;
    }
    if (g.walk.on && !g.inCar && !g.noPath) {
        const float dx = g.walk.to.x - g.player.at.x, dy = g.walk.to.y - g.player.at.y, d = std::hypot(dx, dy);
        if (d > 0.1f) {
            g.player.at.x += dx / d * std::min(d, 1.8f * g.walk.speed * dt);
            g.player.at.y += dy / d * std::min(d, 1.8f * g.walk.speed * dt);
        }
    }
    if (g.inCar) {
        if (g.drive.on && !g.blocked) {
            const float dx = g.drive.to.x - g.car.at.x, dy = g.drive.to.y - g.car.at.y, d = std::hypot(dx, dy);
            g.car.speed = std::min(g.drive.speed, g.car.speed + 5 * dt);
            if (d > 0.1f) {
                g.car.at.x += dx / d * std::min(d, g.car.speed * dt);
                g.car.at.y += dy / d * std::min(d, g.car.speed * dt);
            }
        } else if (!g.drive.on) {
            g.car.at.x += g.car.speed * dt * 0;
        }
        g.player.at = g.car.at;
    }
}

// ---- natives --------------------------------------------------------------
uint64_t g_id = 0;
std::vector<uint64_t> g_cells;
uint64_t g_result[16];

float f(size_t i) {
    float v = 0;
    if (i < g_cells.size()) std::memcpy(&v, &g_cells[i], 4);
    return v;
}
int n(size_t i) { return i < g_cells.size() ? static_cast<int>(g_cells[i]) : 0; }
Entity e(size_t i) {
    Entity out;
    out.a = g_cells[i];
    out.b = g_cells[i + 1];
    return out;
}
Vector3 v(size_t i) {
    Vector3 out;
    std::memcpy(static_cast<void*>(&out), &g_cells[i], 16);
    return out;
}
float* ptr(size_t i) { return reinterpret_cast<float*>(g_cells[i]); }
Body* body(size_t i) {
    const Entity id = e(i);
    for (Body& other : g.others)
        if (id == other.id) return &other;
    return id == g.player.id ? &g.player : id == g.car.id ? &g.car : nullptr;
}
void ret(uint64_t value) { g_result[0] = value; }
void ret(float value) { std::memcpy(g_result, &value, 4); }
void ret(const Vector3& value) { std::memcpy(g_result, &value, 16); }
void ret(const Entity& value) { std::memcpy(g_result, &value, 16); }

const std::map<uint64_t, std::function<void()>>& natives() {
    static const std::map<uint64_t, std::function<void()>> table = {
        {0xD1F0E9882BD42914ull, [] { ret(uint64_t(body(0) != nullptr)); }},                      // DOES_ENTITY_EXIST
        {0x18AFB44582A4E077ull, [] { ret(uint64_t(body(0) && body(0)->dead)); }},                // IS_ENTITY_DEAD
        {0x7736AFC7CCE82124ull, [] { ret(uint64_t(body(0) && body(0)->dead)); }},                // IS_PED_DEAD_OR_DYING
        {0xD225B15A307E896Eull, [] { ret(uint64_t(body(0) == &g.player)); }},                    // IS_ENTITY_A_PED
        {0xF9F5FD94F97BC258ull, [] {                                                            // SET_ENTITY_COORDS
             if (Body* b = body(0)) {
                 b->at = v(2);
                 if (b == &g.player) g.inCar = false;
             }
         }},
        {0xBA3B9AE430D463F9ull, [] { if (Body* b = body(0)) b->heading = f(2); }},               // SET_ENTITY_HEADING
        {0x91692E90E3664484ull, [] {}},                                                         // SET_ENTITY_VELOCITY
        {0x9CE61954D5D63565ull, [] { ret(uint64_t(groundLoaded(v(0).x, v(0).y, ptr(2)))); }},    // GET_GROUND_Z_AND_NORMAL
        {0x5D9D3FC0230C96F5ull, [] { ret(uint64_t(g.water && g.water(v(0).x, v(0).y, ptr(2)))); }},  // GET_WATER_HEIGHT_NO_WAVES
        {0xAD4630A3414E9FF6ull, [] { float z; ret(uint64_t(groundLoaded(mover().at.x, mover().at.y, &z))); }},
        {0x9D5FCC36F5C8DF0Eull, [] {}},                                                         // REQUEST_COLLISION_AT_COORD
        {0x6DEF2C9A2589560Cull, [] { ret(g.carModel); }},                                         // GET_ENTITY_MODEL
        {0x2FAB58182347222Aull, [] { ptr(1)[2] = -0.5f; ptr(2)[2] = 1.0f; }},                    // GET_MODEL_DIMENSIONS
        {0xE2DA35F466854298ull, [] { ret(uint64_t(g.inCar)); }},                                 // IS_PED_IN_ANY_VEHICLE
        {0xE5D157829F6B52FEull, [] { ret(g.inCar ? g.car.id : Entity{}); }},                     // GET_VEHICLE_PED_IS_USING
        {0x8F49AC9944BF22DDull, [] { ret(g.inCar ? g.player.id : Entity{}); }},                  // GET_PED_IN_VEHICLE_SEAT
        {0x5ACC207E04945AEFull, [] { ret(body(0) ? body(0)->speed : 0.0f); }},                   // GET_ENTITY_SPEED
        {0x60ED09180606D50Bull, [] { if (Body* b = body(0)) b->speed = f(2); }},                 // SET_VEHICLE_FORWARD_SPEED
        {0xE9500D321E10C3EDull, [] { g.drive.on = g.walk.on = false; }},                         // CLEAR_PED_TASKS
        {0x9A6288581D5D55D0ull, [] {                                                            // TASK_VEHICLE_DRIVE_TO_COORD
             g.drive = {true, v(4), f(6), g.drive.given + 1};
             g.args["drive"] = {f(6), double(n(7)), double(n(8)), double(n(9)), f(10), f(11)};
         }},
        {0x8705C177A43BB734ull, [] { g.walk = {true, v(2), f(4), g.walk.given + 1}; }},           // TASK_GO_TO_COORD_ANY_MEANS
        {0x75BE663549E37178ull, [] {                                                            // GET_SAFE_COORD_FOR_PED
             ptr(3)[0] = v(0).x;  // the pavement is 5 m north of everything
             ptr(3)[1] = v(0).y + 5;
             ptr(3)[2] = v(0).z;
             ret(uint64_t(1));
         }},
        {0x82CE26F7A3647B42ull, [] { g.drive.speed = f(2); }},                                   // SET_DRIVE_TASK_CRUISE_SPEED
        {0x4F1ED7B7E7660CD7ull, [] {                                                            // GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS
             Vector3 at = body(0) ? body(0)->at : Vector3{};
             at.y += v(2).y;
             ret(at);
         }},
        {0x622A2E49ED7C4747ull, [] { ret(uint64_t(1)); }},                                       // HAS_MODEL_LOADED
        {0xF6740262543ACD06ull, [] { ret(uint64_t(g.args.count("wanted") ? 2 : 0)); }},         // GET_PLAYER_WANTED_LEVEL
        {0x34DBCCABDC3002B3ull, [] {                                                            // GET_CLOSEST_VEHICLE_NODE_WITH_HEADING
             float* out = ptr(2);  // roads every 50 m
             out[0] = std::round(v(0).x / 50) * 50;
             out[1] = std::round(v(0).y / 50) * 50;
             out[2] = 0;
             g.ground(out[0], out[1], &out[2]);
             ptr(3)[0] = g.roadHeading;
             if (g.twoSides) {  // north on the right at x 6, south on the left at -6
                 out[0] = v(0).x > 0 ? 6.0f : -6.0f;
                 ptr(3)[0] = v(0).x > 0 ? 0.0f : 3.14159f;
             }
             ret(uint64_t(1));
         }},
    };
    return table;
}
uint64_t id(const char* line) { return std::strtoull(line, nullptr, 16); }

// Natives found by the name in natives.h rather than by number.
std::map<uint64_t, std::string> g_names;

void callNative() {
    std::memset(g_result, 0, sizeof g_result);
    g.calls.push_back(g_id);
    const auto it = natives().find(g_id);
    if (it != natives().end()) return it->second();
    const std::string& name = g_names[g_id];
    if (name == "PLAYER_PED_ID") ret(g.player.id);
    else if (name == "GET_PED_NEARBY_VEHICLES") {
        // A list of the game's own: how many at 16 bytes, the entities from 40.
        static std::vector<uint64_t> list;
        list.assign(5 + 2 * (g.others.size() + 1), 0);
        list[2] = g.others.size() + 1;
        for (size_t i = 0; i <= g.others.size(); ++i) {
            const Entity& id = i < g.others.size() ? g.others[i].id : g.car.id;
            list[5 + i * 2] = id.a, list[6 + i * 2] = id.b;
        }
        *reinterpret_cast<uint64_t*>(g_cells[2]) = reinterpret_cast<uint64_t>(list.data());
    } else if (name == "IS_ENTITY_A_VEHICLE") ret(uint64_t(body(0) && body(0)->vehicle));
    else if (name == "GET_PLAYER_INDEX") ret(uint64_t(0));
    else if (name == "GET_ENTITY_COORDS") ret(body(0) ? body(0)->at : Vector3{});
    else if (name == "GET_ENTITY_HEADING") ret(body(0) ? body(0)->heading : 0.0f);
    else if (name == "FREEZE_ENTITY_POSITION") { if (Body* b = body(0)) b->frozen = n(2) != 0; }
    else if (name == "GET_HASH_KEY") ret(uint64_t(0xC1EA4));
    else if (name == "SET_PED_INTO_VEHICLE") g.inCar = true;
    else if (name == "CREATE_CAMERA") ret(uint64_t(int64_t(g.camHandle)));
    else if (name == "SET_CAM_COORD") g.cam = v(1);
    else if (name == "SET_CAM_ROT") g.camRot = v(1);
    else if (name == "SET_FOCUS_POS_AND_VEL") g.focus = v(0);
    else if (name == "IS_GAMEPLAY_CAM_RENDERING") ret(uint64_t(g.gameCamOn));
    else if (name == "GET_GAMEPLAY_CAM_COORD") ret(g.gameCam);
    else if (name == "GET_GAMEPLAY_CAM_ROT") ret(g.gameCamRot);
    else {
        std::vector<double> args;
        for (size_t i = 0; i < g_cells.size(); ++i) args.push_back(static_cast<double>(static_cast<int64_t>(g_cells[i])));
        g.args[name] = args;
        if (name == "SET_WEATHER_TYPE" && n(1) && !g.weatherRefused) {
            // Not to stay: only one of the cycle's own, which here is just 0x111.
            if (n(2)) g.weather = g.weatherKept = static_cast<uint32_t>(n(0));
            else if (n(0) == 0x111) g.weather = 0x111, g.weatherKept = 0;
        }
        else if (name == "_SET_WEATHER_TYPE_FROZEN") g.weatherFrozen = n(0) != 0;
        else if (name == "GET_PREV_WEATHER_TYPE_HASH_NAME" || name == "GET_NEXT_WEATHER_TYPE_HASH_NAME") ret(uint64_t(g.weather));
        else if (name == "_GET_FORCED_WEATHER") *reinterpret_cast<uint32_t*>(ptr(0)) = g.weatherKept;
    }
}

void loadNames(const std::string& path) {
    std::ifstream in(path);
    std::string line;
    while (std::getline(in, line)) {
        const size_t paren = line.find('('), hex = line.find("(0x");
        if (paren == std::string::npos || hex == std::string::npos) continue;
        const size_t space = line.rfind(' ', paren);
        g_names[id(line.c_str() + hex + 1)] = line.substr(space + 1, paren - space - 1);
    }
}

void entry(unsigned hi, unsigned lo) {
    reinterpret_cast<Fiber*>((uint64_t(hi) << 32) | lo)->main();
}

void frame() {
    g.frame.clear();
    g.blockedKeyboard = false;
    for (size_t i = 0; i < g_fibers.size(); ++i) {
        if (g_fibers[i]->wake > g.now) continue;
        g_current = g_fibers[i].get();
        swapcontext(&g_scheduler, &g_current->context);
    }
    g_current = nullptr;
    g.lastFrame = g.frame;
    if (!g.weatherFrozen) g.sky = g.weather;
    physics(0.016f);
    g.now += 16;
}
}  // namespace

World& world() { return g; }

void reset() {
    g_fibers.clear();
    g_handlers.clear();
    g = World{};
    g_loading = {};
    if (g_names.empty()) loadNames(NATIVES_H);
    g.player.id.a = 11;
    g.car.id.a = 22;
    g.car.vehicle = true;
    g.car.at = {1000, 1000, 0.5f, 0};
    g.player.at = {0, 0, 1, 0};
    g.ground = [](float, float, float* z) { *z = 0; return true; };
    if (!g_folder.empty()) std::filesystem::remove_all(g_folder);
    // Not everybody's folders are in English.
    char name[] = "/tmp/vicebench-Игры-東京-🌴-XXXXXX";
    g_folder = std::string(mkdtemp(name)) + "/";
}
void attach() { DllMain(reinterpret_cast<HMODULE>(1), DLL_PROCESS_ATTACH, nullptr); }
void run(ULONGLONG ms) {
    for (const ULONGLONG end = g.now + ms; g.now < end;) frame();
}
void press(int key, ULONGLONG heldMs) {
    for (const auto h : g_handlers) h(key, 1, 0, 0, 0, 0, 0);
    run(heldMs);
    for (const auto h : g_handlers) h(key, 1, 0, 0, 0, 1, 1);
    run(48);
}
std::string folder() { return g_folder; }
bool exists(const std::string& name) { return std::filesystem::exists(g_folder + name); }
std::string read(const std::string& name) {
    std::ifstream in(g_folder + name);
    std::stringstream out;
    out << in.rdbuf();
    return out.str();
}
void write(const std::string& name, const std::string& text) { std::ofstream(g_folder + name) << text; }
std::string command(const std::string& json, ULONGLONG timeoutMs) {
    write("vicebench-command.json", json);
    const ULONGLONG end = g.now + timeoutMs;
    while (g.now < end) {
        frame();
        if (!exists("vicebench-result.json")) continue;
        const std::string out = read("vicebench-result.json");
        std::filesystem::remove(g_folder + "vicebench-result.json");
        return out;
    }
    return "no answer";
}
bool shown(const std::string& text) {
    for (const Draw& d : g.lastFrame)
        if (d.kind == 't' && d.text.find(text) != std::string::npos) return true;
    return false;
}
void dump(const std::string& name) {
    const char* to = std::getenv("HUD_DUMP");
    if (!to) return;
    std::ofstream out(std::string(to) + "/" + name + ".txt");
    for (const Draw& d : g.lastFrame) {
        char color[16];
        snprintf(color, sizeof color, "%08x", d.color);
        out << d.kind << '\t' << d.x << '\t' << d.y << '\t' << d.w << '\t' << d.h << '\t' << color << '\t' << d.align << '\t' << d.opacity << '\t' << d.font
            << '\t' << d.part[0] << ',' << d.part[1] << ',' << d.part[2] << ',' << d.part[3] << '\t' << d.text << '\n';
    }
}
}  // namespace host

namespace {
// Real letter widths when HUD_WIDTHS names a table, for pictures of the HUD;
// a rough average is enough for the tests.
float letters(const char* text, int font) {
    static std::map<int, float> table;
    static bool looked = false;
    if (!looked) {
        looked = true;
        if (const char* path = std::getenv("HUD_WIDTHS")) {
            std::ifstream in(path);
            int face, code;
            float wide;
            while (in >> face >> code >> wide) table[face << 24 | code] = wide;
        }
    }
    float sum = 0;
    for (const char* c = text; *c; ++c) {
        if ((*c & 0xC0) == 0x80) continue;
        const auto it = table.find(font << 24 | static_cast<unsigned char>(*c));
        sum += it != table.end() ? it->second : 0.55f;
    }
    return sum;
}
}  // namespace

// ---- Win32 and ViceHook ---------------------------------------------------
using namespace host;
ULONGLONG GetTickCount64() { return g.now; }
SHORT GetAsyncKeyState(int key) { return g.keys[key] ? static_cast<SHORT>(0x8000) : 0; }
// Windows' own path functions, for a system whose paths are UTF-8.
namespace {
std::wstring widen(const std::string& in) {
    std::wstring out;
    for (size_t i = 0; i < in.size();) {
        const unsigned char c = in[i];
        const int more = c < 0x80 ? 0 : c < 0xE0 ? 1 : c < 0xF0 ? 2 : 3;
        wchar_t letter = more == 0 ? c : c & (0x3F >> more);
        for (int k = 1; k <= more; ++k) letter = letter << 6 | (in[i + k] & 0x3F);
        out += letter;
        i += more + 1;
    }
    return out;
}
std::string narrow(const std::wstring& in) {
    std::string out;
    for (const wchar_t c : in) {
        if (c < 0x80) out += static_cast<char>(c);
        else if (c < 0x800) (out += static_cast<char>(0xC0 | c >> 6)) += static_cast<char>(0x80 | (c & 0x3F));
        else if (c < 0x10000) ((out += static_cast<char>(0xE0 | c >> 12)) += static_cast<char>(0x80 | (c >> 6 & 0x3F))) += static_cast<char>(0x80 | (c & 0x3F));
        else (((out += static_cast<char>(0xF0 | c >> 18)) += static_cast<char>(0x80 | (c >> 12 & 0x3F))) += static_cast<char>(0x80 | (c >> 6 & 0x3F))) += static_cast<char>(0x80 | (c & 0x3F));
    }
    return out;
}
}  // namespace

DWORD GetModuleFileNameW(HMODULE, wchar_t* out, DWORD size) {
    const std::wstring path = widen(g_folder + "ViceBenchNatives.asi");
    if (path.size() >= size) return size;  // cut short, as Windows does
    memcpy(out, path.c_str(), (path.size() + 1) * sizeof *out);
    return static_cast<DWORD>(path.size());
}
int MultiByteToWideChar(unsigned, DWORD, const char* in, int length, wchar_t* out, int) {
    const std::wstring wide = widen(std::string(in, length));
    if (out) memcpy(out, wide.data(), wide.size() * sizeof *out);
    return static_cast<int>(wide.size());
}
int WideCharToMultiByte(unsigned, DWORD, const wchar_t* in, int length, char* out, int, const char*, BOOL*) {
    const std::string text = narrow(std::wstring(in, length));
    if (out) memcpy(out, text.data(), text.size());
    return static_cast<int>(text.size());
}
FILE* _wfopen(const wchar_t* path, const wchar_t* mode) { return fopen(narrow(path).c_str(), narrow(mode).c_str()); }
int _wremove(const wchar_t* path) { return remove(narrow(path).c_str()); }
void Sleep(DWORD) {}
HWND GetForegroundWindow() { return reinterpret_cast<HWND>(1); }
DWORD GetWindowThreadProcessId(HWND, DWORD* process) { *process = 1; return 1; }
DWORD GetCurrentProcessId() { return 1; }
BOOL GetClientRect(HWND, RECT* out) {
    const char* size = std::getenv("HUD_SIZE");  // such as 2560x1080
    *out = {0, 0, 1920, 1080};
    if (size) sscanf(size, "%ldx%ld", &out->right, &out->bottom);
    return TRUE;
}
HMODULE GetModuleHandleW(const wchar_t*) { return reinterpret_cast<HMODULE>(1); }
BOOL DisableThreadLibraryCalls(HMODULE) { return TRUE; }
BOOL MoveFileExW(const wchar_t* from, const wchar_t* to, DWORD) { return rename(narrow(from).c_str(), narrow(to).c_str()) == 0; }
void OutputDebugStringA(const char* text) { fputs(text, stderr); }

void scriptRegister(HMODULE, void (*main)()) {
    auto fiber = std::make_unique<Fiber>();
    fiber->main = main;
    getcontext(&fiber->context);
    fiber->context.uc_stack.ss_sp = fiber->stack.data();
    fiber->context.uc_stack.ss_size = fiber->stack.size();
    fiber->context.uc_link = &g_scheduler;
    const uint64_t p = reinterpret_cast<uint64_t>(fiber.get());
    makecontext(&fiber->context, reinterpret_cast<void (*)()>(entry), 2, unsigned(p >> 32), unsigned(p));
    g_fibers.push_back(std::move(fiber));
}
void logLine(const char*) {}
void scriptUnregister(HMODULE) {}
void scriptWait(DWORD ms) {
    Fiber* self = g_current;
    self->wake = g.now + ms;
    swapcontext(&self->context, &g_scheduler);
}
void nativeInit(uint64_t native) { g_id = native; g_cells.clear(); }
void nativePush64(uint64_t cell) { g_cells.push_back(cell); }
uint64_t* nativeCall() { callNative(); return g_result; }
BOOL nativeExists(uint64_t) { return TRUE; }
void keyboardHandlerRegister(KeyboardHandler h) { g_handlers.push_back(h); }
void keyboardHandlerUnregister(KeyboardHandler) {}
void blockGameInput(uint32_t what) { g.blockedKeyboard = g.blockedKeyboard || (what & VH_BLOCK_KEYBOARD); }
void blockGameKey(int) {}
BOOL getPadState(VhPad* out) { *out = VhPad{}; return FALSE; }
int keyToText(DWORD vk, char* out, int cap) {
    if (vk < 0x20 || vk > 0x5A || cap < 2 || (vk > 0x20 && vk < 0x30)) return 0;
    out[0] = static_cast<char>(vk >= 'A' ? vk + 32 : vk);
    out[1] = 0;
    return 1;
}
void drawRect(float x, float y, float w, float h, uint32_t rgba) { g.frame.push_back({'r', x, y, w, h, rgba, "", 0, 1}); }
void drawText(const char* text, float x, float y, float size, uint32_t rgba, int align) {
    g.frame.push_back({'t', x, y, 0, size, rgba, text, align, 1});
}
float getTextWidth(const char* text, float size) { return letters(text, 0) * size * 9 / 16; }
std::vector<std::string> g_textures;
int createTexture(const char* path) {
    for (size_t i = 0; i < g_textures.size(); ++i) if (g_textures[i] == path) return int(i);
    if (!std::filesystem::exists(path)) return -1;
    g_textures.push_back(path);
    return int(g_textures.size()) - 1;
}
void drawImage(int texture, float x, float y, float w, float h, float opacity) {
    g.frame.push_back({'i', x, y, w, h, 0, g_textures.at(size_t(texture)), 0, opacity});
}
// The newer calls. A test can take them away (oldViceHook).
static int newFont(const char*, int weight, BOOL) { return weight >= 700 ? 65 : 64; }
static void textFont(const char* text, float x, float y, float size, uint32_t rgba, int align, int font) {
    g.frame.push_back({'t', x, y, 0, size, rgba, text, align, 1, font - 63});
}
static float widthFont(const char* text, float size, int font) {
    const char* window = std::getenv("HUD_SIZE");
    long w = 1920, h = 1080;
    if (window) sscanf(window, "%ldx%ld", &w, &h);
    return letters(text, font - 63) * size * static_cast<float>(h) / static_cast<float>(w);
}
static void imagePart(int texture, float sx, float sy, float sw, float sh, float x, float y, float w, float h, float opacity) {
    drawImage(texture, x, y, w, h, opacity);
    Draw& d = g.frame.back();
    d.part[0] = sx, d.part[1] = sy, d.part[2] = sw, d.part[3] = sh;
}
void showNotification(const char*) {}
BOOL spawnVehicle(uint64_t model, Vector3 at, float, Vehicle* out) {
    ++g.spawned;
    g.spawnedModel = g.carModel = model;
    g.car.at = at;
    *out = g.car.id;
    scriptWait(0);
    return TRUE;
}
BOOL giveWeapon(Ped, uint32_t weapon) { scriptWait(0); g.weaponGiven = weapon; return TRUE; }
FARPROC GetProcAddress(HMODULE, const char* name) {
    const std::string s = name;
    if (s == "getPadState") return reinterpret_cast<FARPROC>(getPadState);
    if (s == "getTextWidth") return reinterpret_cast<FARPROC>(getTextWidth);
    if (g.oldViceHook) return nullptr;
    if (s == "createFont") return reinterpret_cast<FARPROC>(newFont);
    if (s == "drawTextFont") return reinterpret_cast<FARPROC>(textFont);
    if (s == "getTextWidthFont") return reinterpret_cast<FARPROC>(widthFont);
    if (s == "drawImagePart") return reinterpret_cast<FARPROC>(imagePart);
    if (s == "keyToText") return reinterpret_cast<FARPROC>(keyToText);
    return nullptr;
}
