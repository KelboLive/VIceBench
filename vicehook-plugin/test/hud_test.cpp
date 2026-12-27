// The in-game menu: what each key does, what it asks the app for, and when it
// stays out of the way.
#include <cmath>
#include <algorithm>
#include <filesystem>
#include <fstream>
#include <sstream>

#include "../route.h"
#include "../weather.h"
#include "check.h"
#include "host.h"

using namespace host;

static const std::string kDir = "vicebench-hud\\";
static int g_beat = 0;
static std::string g_extra;

// The app's side: a state file that keeps changing, and requests picked up.
static void state(const std::string& extra) {
    g_extra = extra;
    write(kDir + "state.txt", "beat=" + std::to_string(++g_beat) + "\ncatalog=1\nmenu_key=122\nmenu_label=F11\nadd=Home\nundo=End\nlonger=PgUp\nshorter=PgDn\n" + extra);
}
static std::string g_asked;
static void app(ULONGLONG ms) {
    for (ULONGLONG spent = 0; spent < ms; spent += 160) {
        state(g_extra);
        run(160);
        if (exists(kDir + "request.txt")) {
            g_asked += read(kDir + "request.txt") + "---\n";
            std::filesystem::remove(folder() + kDir + "request.txt");
        }
    }
}
static void start(const std::string& extra = "") {
    write(kDir + "row.png", "x");
    for (const char* name : {"shade-left", "shade-foot", "logo", "track", "stop", "stop-last", "playhead", "map", "map-panel", "map-frame", "map-bar", "map-button", "icon-close", "button", "you", "pin", "place",
                             "key-1", "key-2", "key-3", "row-place", "field", "toast", "recording", "record", "toggle-on", "toggle-off", "star-on", "star-off",
                             "left", "right", "left-dim", "right-dim", "check", "segments", "segment", "line", "line-edge", "line-soft", "point", "point-start",
                             "point-end", "point-on", "eye", "mover", "button-soft"})
        write(kDir + name + (std::string(name) == "map" ? ".jpg" : ".png"), "x");
    for (const char* icon : {"walk", "drive", "fly", "orbit", "preview", "discard", "places", "goto", "start", "vehicle", "weapon", "weather", "wanted", "god", "search", "route", "speed", "height", "climb", "look",
                             "tilt", "lean", "streets", "loop"}) {
        write(kDir + "icon-" + icon + ".png", "x");
        write(kDir + "icon-" + icon + "-on.png", "x");
    }
    write(kDir + "catalog.txt",
          "v|C5DFEB180225A12A|Tempesta|Super\nv|BD6121AD56729DC4|Stockade|Commercial\n"
          "w|63701876|Duke 1922|Pistols\nw|11|Girardi ES9|Pistols\n"
          "p|a|Vice Regal Hotel|Vice Beach|Business|600|0|1\np|b|Port Gellhorn Pier|Port Gellhorn|Landmark|-3000|4000|0\n"
          "p|c|Mount Kalaga Lookout|Mount Kalaga|Nature|300|9000|0\n");
    state(extra);
    run(200);
    app(600);
    g_asked.clear();
}
static constexpr int kMenu = 0x7A, kDown = 0x28, kUp = 0x26, kLeft = 0x25, kRight = 0x27, kEnter = 0x0D, kEsc = 0x1B;

TEST(the_menu_opens_and_closes) {
    start();
    CHECK(!shown("Record a walkthrough"));
    press(kMenu);
    CHECK(shown("Record a walkthrough") && shown("Build a camera route") && shown("Orbit this spot"));
    CHECK(world().blockedKeyboard);
    run(300);
    CHECK(shown("You're at "));
    dump("menu-create");
    press(kEsc);
    run(120);  // it fades out
    CHECK(!shown("Record a walkthrough"));
    CHECK(!world().blockedKeyboard);
}

TEST(the_menu_says_how_to_get_set_up_without_the_app) {
    run(50);
    press(VK_OEM_5)  /* its own default: nobody has told it another */;
    CHECK(shown("Open VIceBench once"));
}

TEST(a_walkthrough_starts_only_after_enter_is_let_go) {
    start();
    press(kMenu);
    press(kDown);
    press(kEnter, 500);  // held for half a second
    CHECK(!exists(kDir + "request.txt"));
    app(800);
    CHECK(has(g_asked, "action=record") && has(g_asked, "kind=walk") && has(g_asked, "z=1.000"));
    CHECK(!shown("Record a walkthrough"));  // nothing left on screen to record into
}

TEST(recording_shows_a_clock_and_how_to_stop) {
    start("recording=1\nrecording_ms=61000\n");
    app(200);
    CHECK(shown("Recording") && shown("1:0") && shown("Stop, then save or discard"));
}

TEST(an_orbit_can_be_saved_as_a_scene) {
    start();
    press(kMenu);
    for (int i = 0; i < 4; ++i) press(kDown);
    press(kRight);
    press(kEnter);
    app(500);
    CHECK(has(g_asked, "action=orbit") && has(g_asked, "leg_ms=3500"));
    state("pending=orbit\nstops=12\nlegs=3500,3500,3500,3500,3500,3500,3500,3500,3500,3500,3500\n");
    app(300);
    CHECK(shown("Save orbit as a scene") && shown("Preview orbit") && shown("Discard orbit"));
    CHECK(shown("Orbit, not saved") && shown("0:38.50") && shown("12 stops"));
    CHECK(!shown("You're at "));
    dump("menu-orbit");
    press(kEnter);  // the first row now, not the one Orbit was on
    app(500);
    CHECK(has(g_asked, "action=save"));
}

TEST(a_camera_route_keeps_its_timeline_with_the_menu_closed) {
    start("pending=route\nstops=6\nlegs=3000,4250,3000,5500,3000\n");
    app(200);
    CHECK(shown("Camera route, not saved") && shown("0:18.75") && shown("4.25 s") && shown("Add stop"));
    CHECK(world().blockedKeyboard);  // the camera has the keys
    dump("timeline");
    press(kMenu);
    run(300);
    CHECK(shown("Save camera route as a scene"));
    dump("menu-route");
}

TEST(a_route_with_no_stops_says_what_to_do) {
    start("pending=route\nstops=0\nlegs=\n");
    app(200);
    CHECK(shown("Fly to your first view and press Home"));
}

TEST(previewing_a_recording_closes_the_menu_first) {
    start("pending=walk\n");
    press(kMenu);
    press(kDown);
    press(kEnter);
    CHECK(!world().blockedKeyboard);
    app(400);
    CHECK(has(g_asked, "action=preview"));
    state("pending=walk\nplaying=1\n");
    app(300);
    press(kMenu);  // the replay owns the keyboard: this stops it, no menu
    CHECK(!shown("Preview walkthrough"));
    app(400);
    CHECK(has(g_asked, "action=stop_preview"));
}

TEST(nothing_is_drawn_or_pressed_during_a_benchmark) {
    start("pending=route\nstops=2\nlegs=3000\n");
    state("hidden=1\npending=route\nstops=2\nlegs=3000\n");
    run(1500);
    CHECK(world().lastFrame.empty());
    press(kMenu);
    CHECK(world().lastFrame.empty() && !world().blockedKeyboard);
    run(60000);  // the app writes nothing meanwhile
    CHECK(world().lastFrame.empty());
}

TEST(going_to_a_place_lands_there_and_tells_the_app) {
    start();
    world().ground = [](float x, float, float* z) { *z = x > 500 ? 87 : 0; return true; };
    press(kMenu);
    press('E');
    CHECK(shown("Go to a place") && shown("3 places"));
    CHECK(shown("Plan a route") && shown("Set camera route start"));
    dump("menu-travel");
    press(kEnter);
    CHECK(shown("Type to search 3 places") && shown("Confirmed"));
    for (const char c : {'R', 'E', 'G', 'A', 'L'}) press(c);
    CHECK(shown("Vice Regal Hotel") && !shown("Port Gellhorn Pier") && shown("1 of 1"));
    press(kEnter);
    app(3000);
    CHECK(std::fabs(world().player.at.x - 600) < 1 && std::fabs(world().player.at.z - 88) < 0.5f);
    CHECK(has(g_asked, "action=arrived") && has(g_asked, "place=a") && has(g_asked, "z=88.000"));
}

TEST(places_filter_by_region_and_zoom) {
    start();
    press(kMenu), press('E'), press(kEnter);
    press(kRight);
    CHECK(shown("Mount Kalaga Lookout") && !shown("Vice Regal Hotel"));
    press(0x09);
    bool part = false;
    for (const Draw& d : world().lastFrame) part |= d.part[2] > 0 && d.part[2] < 2453;
    CHECK(part);
    dump("places-zoomed");
    press(0x08);
    CHECK(shown("Go to a place") && shown("Drive there"));
}

TEST(driving_to_the_picked_place) {
    start();
    press(kMenu), press('E'), press(kDown), press(kDown);
    press(kEnter);
    CHECK(shown("Pick a place first"));
    press(kUp), press(kUp), press(kEnter), press(kEnter);
    app(3000);
    world().inCar = true;
    world().car.at = {0, 0, 0.5f, 0};
    press(kMenu);
    press(kDown), press(kDown);
    CHECK(shown("Vice Regal Hotel"));
    press(kEnter);
    CHECK(world().drive.on && world().drive.to.x == 600);
}

TEST(the_setup_tab_changes_the_world_and_the_next_scene) {
    start();
    press(kMenu), press('Q');
    CHECK(shown("Tempesta") && shown("Duke 1922") && shown("The game's own"));
    dump("menu-setup");
    press(kEnter);
    app(400);
    CHECK(world().spawned == 1 && world().spawnedModel == 0xC5DFEB180225A12Aull);
    press(kDown), press(kEnter);
    app(400);
    CHECK(world().weaponGiven == 0x63701876u);
    press(kDown), press(kRight), press(kRight);
    const auto& w = world().args["SET_WEATHER_TYPE"];
    CHECK(w.size() == 7 && w[1] == 1 && w[2] == 1);  // now and persistent: anything less does nothing
    press(kDown), press(kRight), press(kDown), press(kEnter);
    app(1500);
    CHECK(has(g_asked, "vehicle=" + std::to_string(0xC5DFEB180225A12Aull)));
    CHECK(has(g_asked, "weapon=1668290678") && has(g_asked, "weather=am_sunny") && has(g_asked, "wanted=1") && has(g_asked, "invincible=1"));
}

TEST(space_searches_every_vehicle) {
    start();
    press(kMenu), press('Q'), press(0x20);
    CHECK(shown("Type to search 2 vehicles"));
    press('S'), press('T'), press('O');
    dump("vehicles");
    press(kEnter);
    app(400);
    CHECK(world().spawnedModel == 0xBD6121AD56729DC4ull);
}

TEST(an_app_that_was_closed_is_noticed) {
    start("pending=route\nstops=2\nlegs=3000\n");
    run(5000);
    CHECK(!shown("Camera route, not saved"));
    press(kMenu), press(kDown), press(kEnter);
    CHECK(shown("VIceBench isn't connected"));
}

TEST(a_state_file_from_yesterday_is_not_an_open_app) {
    write(kDir + "row.png", "x");
    state("recording=1\n");
    run(400);
    press(kMenu), press(kDown), press(kEnter);
    CHECK(shown("VIceBench isn't connected"));
}

TEST(it_still_works_under_an_older_vicehook) {
    world().oldViceHook = true;
    start();
    press(kMenu);
    CHECK(shown("Record a walkthrough"));
    press('E'), press(kEnter);
    CHECK(shown("3 places") && !shown("Zoom"));
}

TEST(setup_says_how_to_change_what_it_spawns) {
    start();
    press(kMenu);
    press('Q');  // round to the last tab
    CHECK(shown("Spawn a vehicle") && shown("Change") && shown("All"));
    CHECK(shown("Tempesta"));
    press(kRight);
    CHECK(shown("Stockade"));
    press('D');
    CHECK(shown("Tempesta"));
    press('A');
    CHECK(shown("Stockade"));
    press('S');  // the row below
    press(kRight);
    CHECK(shown("Stockade") && shown("Girardi ES9"));
    dump("setup-keys");
    press('W');
    press(' ');
    CHECK(shown("All types") && shown("Tempesta"));
    press('S'), press('T'), press('O');  // letters, in a list
    CHECK(shown("Stockade") && !shown("Tempesta"));
}

#include "../hud_mouse.h"

// ---- Flying to a route's stops ----------------------------------------------
TEST(a_camera_route_flies_the_camera) {
    world().player.heading = 0;  // north
    start("pending=route\nstops=0\nlegs=\n");
    app(200);
    CHECK(world().player.frozen && mouse::g_looks);
    const float y = world().cam.y;
    press('W', 1000);
    CHECK(world().cam.y > y + 8 && world().cam.y < y + 14);
    app(500);
    const float there = world().cam.y;
    app(500);
    CHECK(std::fabs(world().cam.y - there) < 0.05f);  // it stops
    // Up, and looking down to the right.
    const float z = world().cam.z;
    press('E', 500);
    CHECK(world().cam.z > z + 3);
    mouse::g_nextLook = {500, 250, 0};
    run(32);
    CHECK(std::fabs(world().camRot.x + 20) < 0.1f && std::fabs(world().camRot.z + 40) < 0.1f);
    // A stop is what the camera shows.
    const std::string at = command(R"({"action":"get_position"})");
    CHECK(has(at, "\"cam_pitch\":-20.0") && has(at, "\"cam_yaw\":-40.0"));
    dump("flying");
    // Saved: the player is back.
    state("pending=none\n");
    app(1500);
    CHECK(!world().player.frozen && !mouse::g_looks);
    CHECK(!has(command(R"({"action":"get_position"})"), "cam_x"));
}

TEST(flying_starts_from_the_games_own_view) {
    world().gameCamOn = true;
    world().gameCam = {-10, 10, 1.4f, 0};  // looking back at the player
    world().gameCamRot = {0, 0, 225, 0};
    start();
    run(500);
    state("pending=route\nstops=0\nlegs=\n");
    app(300);
    CHECK(std::fabs(world().cam.x + 10) < 0.01f && std::fabs(world().cam.z - 1.4f) < 0.01f);
}

TEST(a_preview_takes_the_camera_and_flying_goes_on_after) {
    start("pending=route\nstops=2\nlegs=3000\n");
    app(200);
    press('W', 500);
    app(500);
    const float y = world().cam.y;
    CHECK(has(command(R"({"action":"freecam_start","x":900,"y":0,"z":10,"pitch":0,"yaw":0})"), "\"ok\":true"));
    state("pending=route\nplaying=1\nstops=2\nlegs=3000\n");
    app(300);
    CHECK(world().cam.x == 900);
    command(R"({"action":"freecam_stop"})");
    app(1500);
    CHECK(!world().player.frozen);
    state("pending=route\nstops=2\nlegs=3000\n");
    app(300);
    CHECK(world().player.frozen && std::fabs(world().cam.y - y) < 0.1f);
}

TEST(the_menu_holds_the_camera_still_and_can_send_the_player_on_foot) {
    start("pending=route\nstops=0\nlegs=\n");
    app(200);
    press(kMenu);
    const float y = world().cam.y;
    CHECK(mouse::g_isOpen && !mouse::g_looks);
    CHECK(shown("Fly the camera"));
    press(kDown, 200);
    CHECK(world().cam.y == y);
    press(kEnter);
    app(1500);
    CHECK(!world().player.frozen);
    press(kMenu);
    app(300);
    CHECK(!world().player.frozen && shown("Go to your first view"));
}

TEST(f10_ends_flying_for_good) {
    start("pending=route\nstops=0\nlegs=\n");
    app(200);
    world().keys[VK_F10] = true;
    run(32);
    world().keys[VK_F10] = false;
    app(500);
    CHECK(!world().player.frozen && !mouse::g_looks);
}

// ---- The mouse --------------------------------------------------------------

static void point(float x, float y) {  // in the HUD's units: 1600 by 900 here
    mouse::g_next = {};
    mouse::g_next.on = mouse::g_next.draw = true;
    mouse::g_next.x = x / 1600;
    mouse::g_next.y = y / 900;
    mouse::g_next.moved = true;
    run(32);
}
static void click(float x, float y) {
    point(x, y);
    mouse::g_next.click = mouse::g_next.down = true;
    run(32);
    mouse::g_next.down = false;
    run(48);
}
static void wheel(int notches) {
    mouse::g_next.wheel = notches;
    run(32);
}
// The middle of some text on screen.
static bool clickOn(const std::string& text, float dx = 10) {
    for (const Draw& d : world().lastFrame)
        if (d.kind == 't' && d.text.find(text) != std::string::npos) {
            click(d.x * 1600 + dx, d.y * 900 + d.h * 900 * 0.7f);
            return true;
        }
    return false;
}

TEST(the_mouse_opens_tabs_and_runs_rows) {
    start();
    CHECK(!mouse::g_isOpen);
    press(kMenu);
    CHECK(mouse::g_isOpen);
    CHECK(clickOn("Travel"));
    CHECK(shown("Go to a place"));
    dump("mouse-travel");
    CHECK(clickOn("Setup"));
    CHECK(shown("Invincible"));
    CHECK(clickOn("Invincible"));
    CHECK(world().args.count("SET_ENTITY_INVINCIBLE") == 1);
    mouse::g_next.back = true;
    run(48);
    run(120);
    CHECK(!shown("Invincible") && !mouse::g_isOpen);
}

TEST(hovering_picks_a_row_and_stays_put) {
    start();
    press(kMenu);
    for (const char* row : {"Orbit this spot", "Record a drive", "Build a camera route"}) {
        for (const Draw& d : std::vector<Draw>(world().lastFrame))
            if (d.kind == 't' && d.text == row) {
                point(d.x * 1600 + 10, d.y * 900 + d.h * 630);
                break;
            }
        const std::string about = std::string(row) == "Orbit this spot" ? "Circle the camera" : std::string(row) == "Record a drive" ? "Record your driving" : "Fly to each view";
        CHECK(shown(about));
        run(200);
        CHECK(shown(about));  // the list moves as rows grow: still the same one
    }
}

TEST(a_place_is_picked_with_one_click_and_reached_with_two) {
    start();
    press(kMenu);
    clickOn("Travel");
    clickOn("Go to a place");
    CHECK(shown("Vice Regal Hotel"));
    clickOn("Port Gellhorn Pier");
    dump("mouse-places");
    CHECK(shown("Port Gellhorn Pier") && std::fabs(world().player.at.x) < 1);
    clickOn("Port Gellhorn Pier");
    run(6000);
    CHECK(std::fabs(world().player.at.x + 3000) < 5);
}

TEST(the_wheel_scrolls_without_choosing) {
    start();
    std::string many;
    for (int i = 0; i < 40; ++i) many += "p|x" + std::to_string(i) + "|Spot " + std::to_string(100 + i) + "|Vice City|Landmark|" + std::to_string(i * 50) + "|0|0\n";
    write(kDir + "catalog.txt", many);
    state("catalog=2\n");
    app(1500);
    press(kMenu);
    clickOn("Travel");
    clickOn("Go to a place");
    CHECK(shown("Spot 100") && !shown("Spot 112"));
    point(200, 400);
    wheel(-3);
    CHECK(shown("Spot 112"));
    press(kDown);
    CHECK(shown("Spot 101") && !shown("Spot 112"));  // the keys come back to the chosen one
}

TEST(a_wanted_driver_drives_a_getaway) {
    start();
    world().inCar = true;
    world().car.at = {0, 0, 0.5f, 0};
    command(R"({"action":"drive_to_coord","x":3000,"y":0,"z":0})");
    CHECK(world().args["drive"][3] == 786603);
    world().args["wanted"] = {2};
    run(1000);
    CHECK(world().args["drive"][3] == 786603);  // a scene keeps to its own style
    command(R"({"action":"drive_stop"})");
    world().args.erase("wanted");
    press(kMenu);
    clickOn("Travel");
    clickOn("Go to a place");
    clickOn("Port Gellhorn Pier");
    dump("mouse-drive");
    CHECK(clickOn("Drive there", 0));
    CHECK(world().drive.on && world().args["drive"][3] == 786495);
    CHECK(!mouse::g_isOpen);
    world().args["wanted"] = {2};
    run(1000);
    CHECK(world().args["drive"][3] == (1074528293 | 256 | 512 | 2097152));
    CHECK(world().args["drive"][0] == 55);
    world().args.erase("wanted");
    run(1000);
    CHECK(world().args["drive"][3] == 786495);
}

TEST(anywhere_on_the_map_will_do) {
    start();
    world().ground = [](float, float, float* z) { *z = 5; return true; };
    press(kMenu);
    clickOn("Travel");
    clickOn("Go to a place");
    click(1100, 450);
    CHECK(shown("The spot you clicked"));
    dump("mouse-spot");
    CHECK(clickOn("Teleport", 0));
    run(6000);
    CHECK(shown("The spot") == false && !mouse::g_isOpen);
    // The map's middle is its middle in the game too.
    CHECK(std::fabs(world().player.at.x + 3441) < 900 && std::fabs(world().player.at.y - 450) < 900);
}

TEST(the_map_zooms_and_drags) {
    start();
    press(kMenu);
    clickOn("Travel");
    clickOn("Go to a place");
    const auto part = [] {
        for (const Draw& d : world().lastFrame)
            if (d.kind == 'i' && d.part[2] > 0) return std::pair{d.part[0], d.part[2]};
        return std::pair{0.0f, 0.0f};
    };
    const float whole = part().second;
    point(1100, 400);
    wheel(4);
    run(600);
    const auto [left, wide] = part();
    CHECK(wide < whole / 2);
    dump("mouse-zoomed");
    mouse::g_next.click = mouse::g_next.down = true;
    run(32);
    mouse::g_next.x = 1000.0f / 1600;
    run(32);
    mouse::g_next.down = false;
    run(200);
    CHECK(part().first > left + 50);
    CHECK(!shown("The spot you clicked"));  // that was a drag
}

TEST(a_held_arrow_repeats_and_a_click_beside_the_menu_closes_it) {
    start();
    press(kMenu);
    clickOn("Setup");
    CHECK(shown("The game's own"));
    clickOn("Weather");
    for (const Draw& d : std::vector<Draw>(world().lastFrame))
        if (d.kind == 'i' && d.text.find("right.png") != std::string::npos) {
            point(d.x * 1600 + 8, d.y * 900 + 8);
            break;
        }
    world().args.clear();
    mouse::g_next.click = mouse::g_next.down = true;
    int changes = 0;
    for (int i = 0; i < 60; ++i) {
        run(16);
        changes += static_cast<int>(world().args.erase("SET_WEATHER_TYPE"));
    }
    CHECK(changes >= 5);
    mouse::g_next.down = false;
    run(32);
    click(1200, 450);
    CHECK(!mouse::g_isOpen);
}

TEST(a_benchmark_clears_the_screen_at_once) {
    start();
    press(kMenu);
    CHECK(shown("Record a walkthrough"));
    state("hidden=1\n");
    run(200);
    CHECK(world().lastFrame.empty());
}

TEST(the_map_shows_where_you_are_and_how_far_it_is) {
    start();
    press(kMenu);
    clickOn("Travel");
    clickOn("Go to a place");
    clickOn("Port Gellhorn Pier");
    run(400);
    CHECK(shown("You") && shown("Port Gellhorn, 5.0 km away"));
    dump("mouse-you");
}

// ---- Planning a route on the map ----
static void planner() {
    start();
    std::ifstream in("../../src-tauri/hud-assets/roads.txt", std::ios::binary);
    std::ostringstream roads;
    roads << in.rdbuf();
    write(kDir + "roads.txt", roads.str());
    press(kMenu);
    CHECK(clickOn("Plan a route"));
    run(400);
}
// Lets go again without having moved.
static void put(float x, float y) {
    point(x, y);
    mouse::g_next.click = mouse::g_next.down = true;
    run(32);
    mouse::g_next.down = false;
    run(32);
}
static void drag(float x, float y, float toX, float toY) {
    point(x, y);
    mouse::g_next.click = mouse::g_next.down = true;
    run(32);
    for (int i = 1; i <= 5; ++i) mouse::g_next.x = (x + (toX - x) * i / 5) / 1600, mouse::g_next.y = (y + (toY - y) * i / 5) / 900, run(32);
    mouse::g_next.down = false;
    run(48);
}
static int pictures(const std::string& name) {
    int n = 0;
    for (const Draw& d : world().lastFrame) n += d.kind == 'i' && d.text.find("\\" + name + ".png") != std::string::npos;
    return n;
}
static std::string field(const std::string& name) {
    const size_t at = g_asked.rfind("\n" + name + "=");
    if (at == std::string::npos) return "";
    const size_t from = at + name.size() + 2;
    return g_asked.substr(from, g_asked.find('\n', from) - from);
}
static int count(const std::string& all, char c) { return static_cast<int>(std::count(all.begin(), all.end(), c)); }

TEST(a_drive_is_planned_and_saved_from_the_menu) {
    planner();
    CHECK(shown("Click a road for the start") && shown("Driving style") && shown("You"));
    put(1000, 350);
    CHECK(shown("Now click where it goes next"));
    put(1300, 520);
    put(1180, 640);
    CHECK(shown("km, about") && pictures("point-start") == 1 && pictures("point-end") == 1);
    CHECK(pictures("line") > 100);
    run(400);
    dump("plan-drive");
    CHECK(clickOn("Save scene", 0));
    app(600);
    CHECK(has(g_asked, "action=plan\n") && field("kind") == "drive" && field("style") == "Fast" && field("speed") == "22.2");
    CHECK(field("vehicle") == std::to_string(0xC5DFEB180225A12Aull));
    CHECK(count(field("path"), ',') > 5);
    CHECK(has(field("name"), " drive"));
    CHECK(shown("Saving"));
    state("planned=1|Vice Beach drive\n");
    app(300);
    CHECK(shown("Vice Beach drive") && shown("Saved, "));
    dump("plan-saved");
    // Then the same button is for giving it to somebody.
    CHECK(clickOn("Share it", 0));
    app(300);
    CHECK(has(g_asked, "action=share\n"));
    // Another click makes it another route.
    put(1000, 560);
    CHECK(!shown("Saved, ") && shown("Save scene"));
}

TEST(points_are_moved_added_between_and_taken_away) {
    planner();
    clickOn("Walk", 0);
    CHECK(shown("Speed") && !shown("Vehicle"));
    put(900, 300);
    put(1300, 300);
    CHECK(pictures("point") == 0);
    clickOn("Follow the streets");
    put(1100, 300 + 200);
    CHECK(pictures("point") == 1);
    // The one that was last goes along with the pointer.
    drag(1100, 500, 1000, 600);
    CHECK(pictures("point-end") == 1);
    point(1000, 600);
    CHECK(shown("right click to remove"));
    mouse::g_next.back = true;
    run(48);
    CHECK(pictures("point") == 0 && pictures("point-end") == 1);
    press(VK_BACK);
    CHECK(pictures("point") == 1);
    press(0x2E);
    CHECK(shown("Click the map for the start"));
    press(VK_BACK);
    CHECK(pictures("point") == 1);
}

TEST(a_flight_watches_a_spot_like_a_drone) {
    planner();
    clickOn("Fly", 0);
    CHECK(shown("Camera looks") && shown("Lean into turns") && shown("Tilt"));
    put(850, 300);
    put(1150, 250);
    put(1350, 500);
    for (int i = 0; i < 3; ++i) press(kDown);
    CHECK(shown("Where it's going."));
    press(kRight);
    CHECK(shown("Drag the eye onto it") && !shown("Tilt") && !shown("Lean into turns"));
    CHECK(pictures("eye") == 1);
    float x = 0, y = 0;
    for (const Draw& d : world().lastFrame)
        if (d.kind == 'i' && d.text.find("\\eye.png") != std::string::npos) x = d.x * 1600 + 21, y = d.y * 900 + 21;
    drag(x, y, 1100, 560);
    run(1300);
    dump("plan-fly");
    press(kUp), press(kUp);
    press(kRight);  // ends at another height
    CHECK(clickOn("Try it now", 0));
    app(600);
    CHECK(has(g_asked, "action=try_plan\n") && field("kind") == "fly" && field("look") == "spot");
    CHECK(field("height") == "40" && field("end_height") == "8" && has(field("spot"), ","));
    CHECK(!shown("Plan a route") && shown("Measuring the ground first"));
    // Back where it was, when the menu is opened again.
    run(6000);
    press(kMenu);
    run(300);
    CHECK(shown("Camera looks") && pictures("eye") == 1 && shown("Save scene"));
}

TEST(a_route_is_planned_without_a_mouse) {
    start();
    std::ifstream in("../../src-tauri/hud-assets/roads.txt", std::ios::binary);
    std::ostringstream roads;
    roads << in.rdbuf();
    write(kDir + "roads.txt", roads.str());
    write(kDir + "catalog.txt", "v|C5DFEB180225A12A|Tempesta|Super\nv|BD6121AD56729DC4|Stockade|Commercial\np|a|Vice Regal Hotel|Vice Beach|Business|-660|360|1\n");
    state("catalog=2\n");
    app(1500);
    world().player.at.x = -360;
    press(kMenu);
    press(kEnter);
    CHECK(shown("Add where you stand") && !shown("Right click"));
    press(kEnter);
    CHECK(shown("Now click where it goes next"));
    press('P');
    CHECK(shown("Add a place") && shown("Vice Regal Hotel"));
    press(kEnter);
    CHECK(shown("Driving style") && shown("about "));
    CHECK(std::fabs(world().player.at.x + 360) < 1);  // it isn't gone to
    dump("plan-keys");
    // The vehicle comes from the whole list, and nothing is spawned.
    press(VK_SPACE);
    CHECK(shown("Choose a vehicle"));
    press(kDown), press(kEnter);
    CHECK(shown("Stockade") && world().spawned == 0);
    press('E'), press('E');
    CHECK(shown("Camera looks"));
    press('F');
    app(500);
    CHECK(field("kind") == "fly");
    press(kEsc);
    CHECK(shown("Record a walkthrough") && shown("2 points"));
}

TEST(an_island_with_no_road_says_so) {
    planner();
    put(1000, 350);
    press('P');
    press(kEsc);
    const auto at = route::toGame({2107, 1811});
    world().player.at.x = static_cast<float>(at.x), world().player.at.y = static_cast<float>(at.y);
    press(kEnter);
    run(400);
    CHECK(shown("No road leads to point 2"));
    g_asked.clear();
    press('F');
    app(300);
    CHECK(!has(g_asked, "action=plan"));}

TEST(the_weather_shows_stays_and_is_given_back) {
    start();
    press(kMenu), press('Q'), press(kDown), press(kDown);
    press(kRight);
    run(100);
    CHECK(shown("Clear") && world().sky == weather::joaat("am_clear"));
    press(kRight), press(kRight);
    run(100);
    // The second change shows as well: nothing may hold the game's update.
    CHECK(shown("Some clouds") && world().sky == weather::joaat("am_scattered_clouds") && !world().weatherFrozen);
    app(1500);
    world().weather = 0x222;  // a mission's
    app(1200);
    CHECK(world().sky == weather::joaat("am_scattered_clouds"));
    press(kLeft), press(kLeft), press(kLeft);
    run(200);
    CHECK(shown("The game's own") && world().sky == 0x111 && world().weatherKept == 0);
    world().weather = 0x222;
    app(3000);
    CHECK(world().sky == 0x222);  // its own again
    app(500);
    CHECK(has(g_asked, "weather=am_scattered_clouds\n") && has(g_asked, "weather=\n"));
}

TEST(a_weather_the_game_wont_have_is_said) {
    start();
    world().weatherRefused = true;
    press(kMenu), press('Q'), press(kDown), press(kDown), press(kRight);
    run(4500);
    CHECK(shown("The game didn't take that weather") && shown("The game's own"));
    CHECK(has(command(R"({"action":"set_weather","name":"am_rain","frozen":true})"), "kept its own weather"));
    world().weatherRefused = false;
    CHECK(has(command(R"({"action":"set_weather","name":"am_rain","frozen":true})"), "weather set"));
    CHECK(world().sky == weather::joaat("am_rain"));
}

TEST(measuring_a_flight_is_covered) {
    start();
    command(R"({"action":"survey_ground","x":600,"y":0,"dx":1,"dy":0,"reach":60,"step":2,"steps":9})");
    run(200);
    CHECK(shown("Getting your flight ready") && shown("Point 2 of 9"));
    dump("measuring");
    run(4000);
    CHECK(!shown("Getting your flight ready"));  // nothing came after it
    // One that doesn't say how far along it is isn't for a flight.
    command(R"({"action":"survey_ground","x":600,"y":0,"dx":1,"dy":0,"reach":60})");
    run(200);
    CHECK(!shown("Getting your flight ready"));
}
