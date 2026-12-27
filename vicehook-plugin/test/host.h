// A stand-in for the game and for ViceHook: a small world with hills and
// water, a clock that only moves when the plugin waits, and the natives the
// plugin calls. It checks the plugin's own logic. It can't say whether the
// real game treats a native the same way.
#pragma once
#include <windows.h>

#include <functional>
#include <map>
#include <string>
#include <vector>

#include "types.h"

namespace host {

struct Body {
    Entity id;
    Vector3 at{};
    float heading = 0, speed = 0;
    bool frozen = false, vehicle = false, dead = false;
};
struct Drive {
    bool on = false;
    Vector3 to{};
    float speed = 0;
    int given = 0;
};
struct Draw {
    char kind;  // r rect, t text, i image
    float x, y, w, h;
    uint32_t color;
    std::string text;
    int align;
    float opacity;
    int font = 0;                    // 0 ViceHook's own, 1 the HUD's medium, 2 its bold
    float part[4] = {};              // of an image: x, y, w, h in its pixels, when only part is drawn
};

struct World {
    ULONGLONG now = 1000;
    Body player, car;
    std::vector<Body> others;       // the traffic
    bool inCar = false;
    Drive drive, walk;
    bool noPath = false;            // the game's path-finding won't go
    float roadHeading = 0;
    bool twoSides = false;          // a road along y has a lane each way, 12 m apart
    bool blocked = false;           // the car can't move
    bool leaky = false;             // the ground lets the player through
    float loadRadius = 150.0f;      // how far around the player's height ground loads
    ULONGLONG loadMs = 300;         // how long it takes
    std::function<bool(float, float, float*)> ground;  // false: off the map
    std::function<bool(float, float, float*)> water;
    std::map<int, bool> keys;
    std::vector<uint64_t> calls;    // every native id, in order
    std::map<std::string, std::vector<double>> args;  // the last call by name, for the ones worth checking
    std::vector<Draw> frame, lastFrame;
    // The weather: what the game goes to, what it's made to keep, and what the
    // sky shows, which only its weather update changes.
    uint32_t weather = 0x111, weatherKept = 0, sky = 0x111;
    bool weatherFrozen = false, weatherRefused = false;
    int spawned = 0;
    uint64_t spawnedModel = 0, carModel = 0x1234;
    uint32_t weaponGiven = 0;
    Vector3 cam{}, camRot{}, focus{};  // the scripted camera's, and what the world loads around
    int camHandle = 0;              // what CREATE_CAMERA answers
    Vector3 gameCam{}, gameCamRot{};  // the game's own
    bool gameCamOn = false;
    bool oldViceHook = false;       // none of the newer drawing calls
    bool blockedKeyboard = false;   // the game got no keys this frame
};
World& world();

void reset();
void attach();                      // DllMain(DLL_PROCESS_ATTACH)
void run(ULONGLONG ms);             // let that much game time pass, 60 frames a second
void press(int key, ULONGLONG heldMs = 48);  // a key press as ViceHook reports one
std::string folder();               // where the plugin looks for its files
std::string command(const std::string& json, ULONGLONG timeoutMs = 30000);  // send one, get the answer
std::string read(const std::string& name);
void write(const std::string& name, const std::string& text);
bool exists(const std::string& name);
bool shown(const std::string& text);  // some text on screen has this in it
void dump(const std::string& name);  // the frame, for tools/hud-assets/preview.py, when HUD_DUMP names a folder

}  // namespace host
