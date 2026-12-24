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
    CHECK(!world().player.frozen);
    world().camHandle = -1;
    CHECK(has(start(), "didn't make a camera"));
    CHECK(!world().player.frozen);
}

TEST(f10_gives_the_player_back) {
    start();
    world().keys[VK_F10] = true;
    run(32);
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
