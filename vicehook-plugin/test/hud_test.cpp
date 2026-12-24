// The in-game menu: what each key does, what it asks the app for, and when it
// stays out of the way.
#include <cmath>
#include <filesystem>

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
    for (const char* name : {"shade-left", "shade-foot", "logo", "track", "stop", "stop-last", "playhead", "map", "map-panel", "map-bar", "button", "pin", "place",
                             "key-1", "key-2", "key-3", "row-place", "field", "toast", "recording", "record", "toggle-on", "toggle-off", "star-on", "star-off",
                             "left", "right", "left-dim", "right-dim", "check"})
        write(kDir + name + (std::string(name) == "map" ? ".jpg" : ".png"), "x");
    for (const char* icon : {"walk", "drive", "fly", "orbit", "preview", "discard", "places", "goto", "start", "vehicle", "weapon", "weather", "wanted", "god", "search"}) {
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
    press(kEsc);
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
    for (int i = 0; i < 3; ++i) press(kDown);
    press(kRight);
    press(kEnter);
    app(500);
    CHECK(has(g_asked, "action=orbit") && has(g_asked, "leg_ms=3500"));
    state("pending=orbit\nstops=12\nlegs=3500,3500,3500,3500,3500,3500,3500,3500,3500,3500,3500\n");
    app(300);
    CHECK(shown("Save orbit as a scene") && shown("Preview orbit") && shown("Discard orbit"));
    CHECK(shown("Orbit, not saved") && shown("0:38.50") && shown("12 stops"));
    dump("menu-orbit");
    press(kEnter);  // the first row now, not the one Orbit was on
    app(500);
    CHECK(has(g_asked, "action=save"));
}

TEST(a_camera_route_keeps_its_timeline_with_the_menu_closed) {
    start("pending=route\nstops=6\nlegs=3000,4250,3000,5500,3000\n");
    app(200);
    CHECK(shown("Camera route, not saved") && shown("0:18.75") && shown("4.25 s") && shown("Add stop"));
    CHECK(!world().blockedKeyboard);
    dump("timeline");
    press(kMenu);
    run(300);
    CHECK(shown("Save camera route as a scene"));
    dump("menu-route");
}

TEST(a_route_with_no_stops_says_what_to_do) {
    start("pending=route\nstops=0\nlegs=\n");
    app(200);
    CHECK(shown("Go to your first spot and press Home"));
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
    press(kMenu), press('E'), press(kDown);
    press(kEnter);
    CHECK(shown("Pick a place first"));
    press(kUp), press(kEnter), press(kEnter);
    app(3000);
    world().inCar = true;
    world().car.at = {0, 0, 0.5f, 0};
    press(kMenu);
    press(kDown);
    CHECK(shown("Vice Regal Hotel"));
    press(kEnter);
    CHECK(world().drive.on && world().drive.to.x == 600);
}

TEST(the_setup_tab_changes_the_world_and_the_next_scene) {
    start();
    press(kMenu), press('Q');
    CHECK(shown("Tempesta") && shown("Duke 1922") && shown("Clear"));
    dump("menu-setup");
    press(kEnter);
    app(400);
    CHECK(world().spawned == 1 && world().spawnedModel == 0xC5DFEB180225A12Aull);
    press(kDown), press(kEnter);
    app(400);
    CHECK(world().weaponGiven == 0x63701876u);
    press(kDown), press(kRight);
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
    press(kMenu), press(kEnter);
    CHECK(shown("Open VIceBench to record"));
}

TEST(a_state_file_from_yesterday_is_not_an_open_app) {
    write(kDir + "row.png", "x");
    state("recording=1\n");
    run(400);
    press(kMenu), press(kEnter);
    CHECK(shown("Open VIceBench to record"));
}

TEST(it_still_works_under_an_older_vicehook) {
    world().oldViceHook = true;
    start();
    press(kMenu);
    CHECK(shown("Record a walkthrough"));
    press('E'), press(kEnter);
    CHECK(shown("3 places") && !shown("Zoom"));
}
