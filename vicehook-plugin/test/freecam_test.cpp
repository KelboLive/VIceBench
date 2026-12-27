// The scripted camera: even movement, by the clock, looking the right way.
#include <cmath>

#include "check.h"
#include "host.h"

using namespace host;

static std::string start(const char* more = "") {
    return command(std::string(R"({"action":"freecam_start","x":0,"y":0,"z":10,"pitch":0,"yaw":350)") + more + "}");
}
static bool near(float a, float b, float by) { return std::fabs(a - b) < by; }

TEST(glides_evenly_and_arrives_on_time) {
    CHECK(has(start(), "\"ok\":true"));
    CHECK(has(command(R"({"action":"freecam_set","x":300,"y":0,"z":10,"pitch":0,"yaw":10,"ms":3000})"), "\"ok\":true"));
    run(1000);
    const float third = world().cam.x;
    run(1000);
    // A hundred metres each second, not a leap and a wait.
    CHECK(near(world().cam.x - third, 100, 3));
    CHECK(third > 80 && third < 110);
    CHECK(near(world().camRot.z, 363, 2) || near(world().camRot.z, 3, 2));  // the short way round
    run(1400);
    CHECK(near(world().cam.x, 300, 1));
    CHECK(near(world().focus.x, world().cam.x, 0.01f));  // the world loads where it looks
}

// Two seconds east, two seconds north, as a drone.
static void corner(const char* extra = "") {
    start(extra);
    command(R"({"action":"freecam_set","x":100,"y":0,"z":10,"pitch":0,"yaw":350,"ms":2000,"smooth":true,"next_x":100,"next_y":100,"next_z":10,"next_pitch":0,"next_yaw":350,"next_ms":2000})");
}

TEST(a_drone_flies_through_its_stops_without_a_hitch) {
    start();
    float last = 0, fastest = 0, slowest = 1e9f;
    for (int stop = 1; stop <= 4; ++stop) {
        const std::string x = std::to_string(stop * 100), next = std::to_string(stop * 100 + 100);
        command(R"({"action":"freecam_set","x":)" + x + R"(,"y":0,"z":10,"pitch":0,"yaw":0,"ms":2000,"smooth":true)" +
                (stop < 4 ? R"(,"next_x":)" + next + R"(,"next_y":0,"next_z":10,"next_pitch":0,"next_yaw":0,"next_ms":2000})" : "}"));
        for (int i = 0; i < 20; ++i) {
            run(100);
            const float step = world().cam.x - last;
            last = world().cam.x;
            if (stop == 2 || stop == 3) fastest = std::max(fastest, step), slowest = std::min(slowest, step);
            if (stop == 1 && i == 1) CHECK(step < 3);  // sets off gently
            if (stop == 4 && i == 19) CHECK(step < 3);  // and comes to rest
        }
    }
    CHECK(slowest > 4 && fastest < 7);  // 50 m a second all the way through
    run(1000);
    CHECK(near(world().cam.x, 400, 1));
}

TEST(a_drone_never_swings_past_a_stop) {
    corner();
    float furthest = 0;
    for (int i = 0; i < 20; ++i) run(100), furthest = std::max(furthest, world().cam.x);
    command(R"({"action":"freecam_set","x":100,"y":100,"z":10,"pitch":0,"yaw":350,"ms":2000,"smooth":true})");
    for (int i = 0; i < 30; ++i) run(100), furthest = std::max(furthest, world().cam.x);
    CHECK(furthest < 100.5f);
    CHECK(near(world().cam.y, 100, 1));
}

TEST(a_drone_keeps_its_spot_in_the_middle) {
    start(R"(,"look_x":50,"look_y":100,"look_z":10)");
    command(R"({"action":"freecam_set","x":100,"y":0,"z":10,"pitch":0,"yaw":0,"ms":2000,"smooth":true,"look_x":50,"look_y":100,"look_z":10})");
    for (int i = 0; i < 25; ++i) {
        run(100);
        const float yaw = std::atan2(-(50 - world().cam.x), 100 - world().cam.y) / 0.0174533f;
        CHECK(near(std::remainder(world().camRot.z - yaw, 360.0f), 0, 0.2f));
        CHECK(near(world().camRot.x, 0, 0.2f));
    }
}

TEST(a_drone_leans) {
    start();
    command(R"({"action":"freecam_set","x":100,"y":0,"z":10,"pitch":0,"yaw":0,"roll":8,"ms":1000,"smooth":true})");
    run(2500);
    CHECK(near(world().camRot.y, 8, 0.2f));
}

TEST(a_cut_is_there_at_once) {
    start();
    command(R"({"action":"freecam_set","x":900,"y":5,"z":10,"pitch":0,"yaw":0,"cut":true})");
    run(32);
    CHECK(near(world().cam.x, 900, 0.01f));
}

TEST(a_camera_numbered_zero_works_and_minus_one_does_not) {
    CHECK(has(start(), "\"ok\":true"));
    CHECK(world().player.frozen);
    CHECK(has(command(R"({"action":"freecam_stop"})"), "freecam stopped"));
    run(1500);  // held until the ground is back
    CHECK(!world().player.frozen);
    world().camHandle = -1;
    CHECK(has(start(), "didn't make a camera"));
    CHECK(!world().player.frozen);
}

TEST(f10_gives_the_player_back) {
    start();
    world().keys[VK_F10] = true;
    run(1500);
    CHECK(!world().player.frozen);
    CHECK(has(command(R"({"action":"freecam_set","x":1,"y":1,"z":1,"pitch":0,"yaw":0})"), "not active"));
}

TEST(without_a_pose_it_looks_where_the_player_looks) {
    world().player.heading = 1.5708f;  // radians, as the game has it
    command(R"({"action":"freecam_start"})");
    run(32);
    CHECK(near(world().camRot.z, 90, 0.1f));
}

TEST(speaks_radians_when_the_game_does) {
    // North-east of the player, looking back at them.
    world().gameCamOn = true;
    world().gameCam = {10, 10, 1.4f, 0};
    world().gameCamRot = {0, 0, 2.3562f, 0};
    run(500);
    start();
    run(32);
    CHECK(near(world().camRot.z, 350 * 0.0174533f, 0.01f));
}

TEST(god_mode_from_the_scene_outlives_the_camera) {
    command(R"({"action":"set_invincible","on":true})");
    start();
    command(R"({"action":"freecam_stop"})");
    CHECK(world().args["SET_ENTITY_INVINCIBLE"][2] == 1);
}

TEST(a_flight_leaves_the_player_on_solid_ground) {
    world().player.at = Vector3{0, 0, 40};  // jumping, or let go in the air
    start();
    CHECK(world().player.frozen);
    run(4000);
    world().loadMs = 1200;  // the ground went while the camera was away
    command(R"({"action":"freecam_stop"})");
    run(400);
    CHECK(world().player.frozen);
    run(4000);
    CHECK(!world().player.frozen);
    CHECK(std::fabs(world().player.at.z - 1) < 0.6f);
    // Off again before they were let go: held for the whole flight.
    start();
    command(R"({"action":"freecam_stop"})");
    start();
    run(5000);
    CHECK(world().player.frozen);
}
