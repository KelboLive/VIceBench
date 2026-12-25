// The map's roads: the same way along them as the app's planner finds.
#include <cmath>
#include <fstream>
#include <sstream>

#include "../route.h"
#include "check.h"

static std::string fileText(const char* path) {
    std::ifstream in(path, std::ios::binary);
    std::ostringstream all;
    all << in.rdbuf();
    return all.str();
}

static route::Line spots(const std::string& text) {
    route::Line out;
    std::istringstream in(text);
    for (std::string one; in >> one;) out.push_back({atof(one.c_str()), atof(one.c_str() + one.find(',') + 1)});
    return out;
}

TEST(routes_are_the_ones_the_app_plans) {
    CHECK(route::load(fileText("../../src-tauri/hud-assets/roads.txt")));
    std::istringstream rows(fileText("routes.txt"));
    int n = 0;
    for (std::string row; std::getline(rows, row); ++n) {
        const size_t a = row.find('|'), b = row.find('|', a + 1);
        std::istringstream head(row.substr(0, a));
        std::string kind;
        int streets = 0, round = 0, cut = 0;
        head >> kind >> streets >> round >> cut;
        route::Shape shape;
        shape.kind = kind == "Drive" ? route::Kind::Drive : kind == "Walk" ? route::Kind::Walk : route::Kind::Fly;
        shape.streets = streets, shape.roundTrip = round;
        shape.points = spots(row.substr(a + 1, b - a - 1));
        const route::Line path = spots(row.substr(b + 1));
        const route::Route planned = route::plan(shape);
        CHECK(planned.cutOff == cut);
        CHECK(planned.path.size() == path.size());
        double worst = 0;
        for (size_t i = 0; i < path.size() && i < planned.path.size(); ++i)
            worst = std::max(worst, std::hypot(path[i].x - planned.path[i].x, path[i].y - planned.path[i].y));
        CHECK(worst < 0.1);
    }
    CHECK(n >= 10);
}

TEST(a_road_file_that_is_not_one_changes_nothing) {
    CHECK(route::load(fileText("../../src-tauri/hud-assets/roads.txt")));
    CHECK(!route::load("<html>no such file</html>"));
    CHECK(route::ready());
}
