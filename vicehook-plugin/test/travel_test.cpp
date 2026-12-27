// Landing after a teleport, and driving to a place.
#include <cmath>

#include "check.h"
#include "host.h"

using namespace host;

static void hillAt(float height) {
    world().ground = [height](float x, float, float* z) {
        *z = x > 500 ? height : 0;
        return true;
    };
}

static void landsOnHill(float height) {
    hillAt(height);
    CHECK(has(command(R"({"action":"teleport","x":600,"y":0,"ground":true})"), "\"ok\":true"));
    CHECK(std::fabs(world().player.at.z - (height + 1)) < 0.5f);
    CHECK(!world().player.frozen);
    run(3000);
    CHECK(std::fabs(world().player.at.z - (height + 1)) < 0.5f);
}
TEST(lands_on_flat_ground) { landsOnHill(3); }
TEST(lands_on_a_hill) { landsOnHill(87); }
TEST(lands_on_a_high_hill) { landsOnHill(310); }
TEST(lands_on_a_mountain) { landsOnHill(640); }

TEST(the_answer_carries_the_height_that_was_found) {
    hillAt(87);
    CHECK(has(command(R"({"action":"teleport","x":600,"y":0,"ground":true})"), "\"z\":88.000"));
}

TEST(goes_back_when_there_is_no_ground) {
    world().ground = [](float x, float, float* z) { *z = 0; return x < 500; };
    const std::string answer = command(R"({"action":"teleport","x":600,"y":0,"ground":true})");
    CHECK(has(answer, "\"ok\":false"));
    CHECK(has(answer, "back where you were"));
    CHECK(std::fabs(world().player.at.x) < 1);
    CHECK(!world().player.frozen);
}

TEST(lands_on_the_water_not_on_its_bed) {
    hillAt(-12);
    world().water = [](float x, float, float* z) { *z = 0.2f; return x > 500; };
    CHECK(has(command(R"({"action":"teleport","x":600,"y":0,"ground":true})"), "\"water\":true"));
    CHECK(std::fabs(world().player.at.z - 0.7f) < 1);
}

TEST(brings_the_car_along) {
    hillAt(87);
    world().inCar = true;
    world().car.at = {0, 0, 0.5f, 0};
    CHECK(has(command(R"({"action":"teleport","x":600,"y":0,"ground":true})"), "\"ok\":true"));
    CHECK(world().inCar);
    CHECK(std::fabs(world().car.at.x - 600) < 1);
    CHECK(world().car.at.z > 87);
}

TEST(a_captured_spot_is_used_exactly) {
    hillAt(87);
    CHECK(has(command(R"({"action":"teleport","x":600,"y":5,"z":88,"heading":1.5})"), "\"ok\":true"));
    CHECK(std::fabs(world().player.at.z - 88) < 0.1f);
    CHECK(std::fabs(world().player.heading - 1.5f) < 0.01f);
}

TEST(someone_who_sinks_through_is_taken_home) {
    hillAt(20);
    CHECK(has(command(R"({"action":"teleport","x":600,"y":0,"ground":true})"), "\"ok\":true"));
    world().leaky = true;
    for (int i = 0; i < 2000 && world().player.at.x > 500; ++i) run(16);
    CHECK(world().player.at.x < 500);
}

TEST(teleport_needs_a_height_or_ground) {
    CHECK(has(command(R"({"action":"teleport","x":600,"y":0})"), "\"ok\":false"));
}

static void sitInCar() {
    world().inCar = true;
    world().car.at = {0, 0, 0.5f, 0};
}

TEST(drives_there_and_stops) {
    sitInCar();
    CHECK(has(command(R"({"action":"drive_to_coord","x":610,"y":8,"z":0})"), "\"ok\":true"));
    // The arguments Kerosene's author checked in game: mode 1, calm style, -1.
    const auto& a = world().args["drive"];
    CHECK(a[0] == 15 && a[1] == 1 && a[2] == 0 && a[3] == 786603 && a[4] == 7.5 && a[5] == -1);
    CHECK(world().drive.to.x == 600 && world().drive.to.y == 0);  // the road, not the point beside it
    CHECK(has(command(R"({"action":"get_drive"})"), "\"active\":true"));
    run(60000);
    CHECK(has(command(R"({"action":"get_drive"})"), "\"status\":\"arrived\""));
    CHECK(world().car.speed < 0.1f);
    CHECK(std::hypot(world().car.at.x - 600, world().car.at.y) < 20);
}

TEST(driving_needs_a_car) {
    CHECK(has(command(R"({"action":"drive_to_coord","x":610,"y":8,"z":0})"), "get in a vehicle"));
}

TEST(a_driving_key_takes_the_wheel_back) {
    sitInCar();
    command(R"({"action":"drive_to_coord","x":3000,"y":0,"z":0})");
    run(2000);
    world().keys['A'] = true;
    run(100);
    CHECK(!world().drive.on);
    CHECK(has(command(R"({"action":"get_drive"})"), "you took the wheel"));
}

TEST(a_stuck_car_is_asked_again_and_then_given_up_on) {
    sitInCar();
    world().blocked = true;
    command(R"({"action":"drive_to_coord","x":3000,"y":0,"z":0})");
    run(35000);
    CHECK(world().drive.given == 2);
    run(200000);
    CHECK(has(command(R"({"action":"get_drive"})"), "isn't moving"));
}

// The styles are flags: a digit off is another way of driving.
TEST(the_driving_style_arrives_exactly) {
    sitInCar();
    CHECK(has(command(R"({"action":"drive_to_coord","x":900,"y":0,"z":0,"speed":25,"driving_style":1076626405})"), "\"ok\":true"));
    CHECK(world().args["drive"][3] == 1076626405);
}

TEST(a_route_is_driven_through_without_slowing_down) {
    sitInCar();
    CHECK(has(command(R"({"action":"drive_route","path":"0,0,0 400,0,0 400,400,0 800,400,0","speed":25,"driving_style":786603})"), "\"ok\":true"));
    CHECK(world().drive.to.x == 400 && world().drive.to.y == 0);  // the start is where it is already
    float slowest = 99;
    bool corner = false;
    for (int i = 0; i < 400 && !(world().drive.to.x == 800); ++i) {
        run(100);
        if (i > 100) slowest = std::min(slowest, world().car.speed);
        corner |= world().drive.to.x == 400 && world().drive.to.y == 400;
    }
    CHECK(corner);
    CHECK(slowest > 24);  // only the end is worth braking for
    CHECK(has(command(R"({"action":"get_drive"})"), "\"active\":true"));
    run(60000);
    CHECK(has(command(R"({"action":"get_drive"})"), "\"status\":\"arrived\""));
    CHECK(std::hypot(world().car.at.x - 800, world().car.at.y - 400) < 20);
}

TEST(a_straight_road_is_one_long_drive) {
    sitInCar();
    std::string path = "0,0,0";
    for (int i = 1; i <= 12; ++i) path += " " + std::to_string(i * 150) + ",0,0";
    command(R"({"action":"drive_route","path":")" + path + R"(","speed":50,"driving_style":786495})");
    CHECK(world().drive.to.x == 450);  // not the next point, which he'd brake for
    float closest = 1e9f;
    for (int i = 0; i < 260 && world().drive.to.x < 1800; ++i) {
        run(100);
        closest = std::min(closest, world().drive.to.x - world().car.at.x);
    }
    CHECK(closest > 200);
    CHECK(world().drive.given < 9);  // twelve points
    run(60000);
    CHECK(has(command(R"({"action":"get_drive"})"), "\"status\":\"arrived\""));
}

static host::Body truck(float x, float y, float heading, float speed) {
    host::Body one;
    one.id.a = 40 + world().others.size();
    one.at = {x, y, 0.5f, 0};
    one.heading = heading;
    one.speed = speed;
    one.vehicle = true;
    return one;
}

TEST(slows_down_for_a_truck_in_front) {
    sitInCar();
    world().others = {truck(0, 160, 0, 6)};
    command(R"({"action":"drive_route","path":"0,0,0 0,1500,0 0,3000,0","speed":35,"driving_style":786495})");
    float nearest = 1e9f, fastest = 0;
    for (int i = 0; i < 300; ++i) {
        run(100);
        nearest = std::min(nearest, world().others[0].at.y - world().car.at.y);
        fastest = std::max(fastest, world().car.speed);
    }
    CHECK(fastest > 15);  // while it was far off
    CHECK(nearest > 4);
    world().others.clear();
    run(8000);
    CHECK(world().car.speed > 34);
}

TEST(only_what_is_in_the_way_slows_it_down) {
    sitInCar();
    constexpr float kAround = 3.14159f;
    // Parked beside the road, in the next lane, coming the other way far off, on a bridge.
    world().others = {truck(5, 120, 0, 0), truck(-4, 200, 0, 5), truck(0, 900, kAround, 20), truck(0, 300, 0, 0)};
    world().others.back().at.z = 9;
    command(R"({"action":"drive_route","path":"0,0,0 0,1500,0 0,3000,0","speed":20,"driving_style":786495})");
    run(6000);
    for (int i = 0; i < 100; ++i) {
        run(100);
        CHECK(world().car.speed > 19);
    }
}

TEST(a_route_goes_round_until_told_to_stop) {
    sitInCar();
    command(R"({"action":"drive_route","path":"0,0,0 300,0,0 300,300,0 0,300,0","speed":30,"loop":true})");
    int home = 0;
    bool was = false;
    for (int i = 0; i < 1500; ++i) {
        run(100);
        const bool there = world().drive.to.x == 0 && world().drive.to.y == 0;
        home += there && !was;
        was = there;
    }
    CHECK(home >= 2);
    CHECK(has(command(R"({"action":"drive_stop"})"), "stopped driving"));
}

TEST(a_route_keeps_to_its_own_side_of_the_road) {
    sitInCar();
    world().twoSides = true;
    // Points down the middle, a little nearer the oncoming lane.
    command(R"({"action":"drive_route","path":"-1,0,0 -1,300,0 -1,600,0","speed":20})");
    CHECK(world().drive.to.x == 6);
    command(R"({"action":"drive_route","path":"1,0,0 1,-300,0 1,-600,0","speed":20})");
    CHECK(world().drive.to.x == -6);
}

TEST(a_wedged_car_is_put_back_on_the_road) {
    sitInCar();
    world().car.at.y = 14;
    world().blocked = true;
    command(R"({"action":"drive_route","path":"0,0,0 400,0,0 800,0,0","speed":25,"driving_style":786468})");
    run(11000);
    CHECK(world().drive.to.x == 800);  // the point after, in case that one can't be reached
    run(6000);
    CHECK(std::fabs(world().car.at.y) < 1);
}

TEST(a_rider_who_is_thrown_off_gets_back_on) {
    sitInCar();
    command(R"({"action":"drive_route","path":"0,0,0 400,0,0 800,0,0","speed":25,"driving_style":786468})");
    CHECK(world().args["SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE"].back() == 1);
    run(5000);
    world().inCar = false;
    world().car.speed = 0;
    world().drive.on = false;
    run(1000);
    CHECK(!world().inCar);  // a moment to land
    CHECK(has(command(R"({"action":"get_drive"})"), "\"active\":true"));
    run(1500);
    CHECK(world().inCar);
    CHECK(world().drive.on);
    run(60000);
    CHECK(has(command(R"({"action":"get_drive"})"), "\"status\":\"arrived\""));
    CHECK(world().args["SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE"].back() == 0);
}

TEST(getting_out_ends_the_drive) {
    sitInCar();
    command(R"({"action":"drive_route","path":"0,0,0 400,0,0 800,0,0","speed":25})");
    run(3000);
    world().keys['F'] = true;
    run(200);
    world().keys['F'] = false;
    world().inCar = false;
    run(3000);
    CHECK(!world().inCar);
    CHECK(has(command(R"({"action":"get_drive"})"), "you left the driver's seat"));
}

TEST(a_route_needs_points_and_a_car) {
    CHECK(has(command(R"({"action":"drive_route","path":"0,0,0 400,0,0"})"), "get in a vehicle"));
    sitInCar();
    CHECK(has(command(R"({"action":"drive_route","path":"nonsense"})"), "the route is empty"));
}

static const char* kSeat = R"({"action":"seat_in_vehicle","model":"10880000000000000001","x":600,"y":5,"z":88,"heading":1.5})";

TEST(a_recorded_drive_starts_at_the_wheel) {
    hillAt(87.5f);
    CHECK(has(command(kSeat), "\"ok\":true"));
    CHECK(world().spawnedModel == 10880000000000000001ull);
    CHECK(world().inCar);
    CHECK(std::fabs(world().car.at.x - 600) < 1 && std::fabs(world().car.at.z - 88) < 0.5f);
    CHECK(std::fabs(world().car.heading - 1.5f) < 0.01f);
    CHECK(!world().car.frozen);
    // The next run: the same car, taken back to the start.
    world().car.at.x = 900;
    CHECK(has(command(kSeat), "\"ok\":true"));
    CHECK(world().spawned == 1);
    CHECK(std::fabs(world().car.at.x - 600) < 1);
}

TEST(the_position_says_what_is_being_driven) {
    CHECK(!has(command(R"({"action":"get_position"})"), "vehicle"));
    sitInCar();
    CHECK(has(command(R"({"action":"get_position"})"), "\"vehicle\":\"4660\""));
}

TEST(the_camera_keeps_moving_during_a_teleport) {
    hillAt(640);
    command(R"({"action":"show_toast","text":"hello"})");
    write("vicebench-command.json", R"({"action":"teleport","x":600,"y":0,"ground":true})");
    run(1000);
    CHECK(!exists("vicebench-result.json"));  // still looking for the ground
    bool toast = false;
    for (const Draw& d : world().lastFrame) toast |= d.text == "hello";
    CHECK(toast);
}

TEST(a_planned_drive_starts_on_the_road_facing_the_route) {
    hillAt(40);
    world().roadHeading = 3.1f;  // the road's own way is the other one
    CHECK(has(command(R"({"action":"seat_in_vehicle","model":"77","x":610,"y":8,"road":true,"heading":0.1})"), "\"ok\":true"));
    CHECK(world().inCar && world().spawnedModel == 77);
    CHECK(std::fabs(world().car.at.x - 600) < 1 && std::fabs(world().car.at.y) < 1);
    CHECK(std::fabs(world().car.at.z - 41) < 1);
    CHECK(std::fabs(world().car.heading + 0.04f) < 0.02f);
    CHECK(!world().car.frozen && !world().player.frozen);
}

TEST(walks_there_on_the_pavement) {
    CHECK(has(command(R"({"action":"walk_to_coord","x":40,"y":0,"speed":3.5})"), "\"ok\":true"));
    CHECK(world().walk.speed == 2.0f);
    CHECK(world().walk.to.y == 5);
    CHECK(has(command(R"({"action":"get_walk"})"), "\"active\":true"));
    run(20000);
    CHECK(has(command(R"({"action":"get_walk"})"), "\"status\":\"arrived\""));
    CHECK(!world().walk.on);
    CHECK(has(command(R"({"action":"walk_to_coord","x":40,"y":5})"), "already there"));
}

TEST(a_movement_key_ends_the_walk) {
    command(R"({"action":"walk_to_coord","x":400,"y":0})");
    run(2000);
    world().keys['W'] = true;
    run(100);
    CHECK(!world().walk.on);
    CHECK(has(command(R"({"action":"get_walk"})"), "you took over"));
}

TEST(a_walk_with_no_way_there_says_so) {
    world().noPath = true;
    command(R"({"action":"walk_to_coord","x":400,"y":0})");
    run(10000);
    CHECK(world().args.count("TASK_GO_STRAIGHT_TO_COORD") == 1);
    run(40000);
    CHECK(has(command(R"({"action":"get_walk"})"), "no way there"));
}

TEST(walking_needs_feet) {
    sitInCar();
    CHECK(has(command(R"({"action":"walk_to_coord","x":40,"y":0})"), "get out of the vehicle"));
    CHECK(has(command(R"({"action":"teleport","x":600,"y":0,"ground":true,"on_foot":true})"), "\"ok\":true"));
    CHECK(!world().inCar);
    CHECK(has(command(R"({"action":"walk_to_coord","x":640,"y":0})"), "\"ok\":true"));
}

TEST(a_survey_finds_the_ground_and_the_tower_beside_it) {
    world().ground = [](float x, float, float* z) { *z = x > 640 && x < 660 ? 120.0f : 10.0f; return true; };
    const std::string answer = command(R"({"action":"survey_ground","x":600,"y":0,"dx":1,"dy":0,"reach":60})");
    CHECK(has(answer, "\"z\":10.00"));
    CHECK(has(answer, "\"top\":120.00"));
    CHECK(!world().player.frozen);
    CHECK(has(command(R"({"action":"survey_ground","x":600,"y":0,"dx":0,"dy":1,"reach":60})"), "\"top\":10.00"));
}
