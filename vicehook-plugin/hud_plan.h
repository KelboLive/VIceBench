// Planning a route on the map, inside the menu: click where it goes, pick how,
// try it, save it. The app has the same screen (frontend/src/tabs/scenes/
// planner) and both follow the roads the same way (route.h), so a route is the
// same wherever it's made. Saving and running it are the app's.
//
// Part of hud.h, which includes it once what it draws with is there.
#pragma once

namespace hud {

struct Choice {
    const char* name;
    float value;
};
constexpr Choice kDriveSpeeds[] = {{"50 km/h", 13.9f}, {"80 km/h", 22.2f}, {"120 km/h", 33.3f}, {"180 km/h", 50.0f}};
constexpr Choice kWalkSpeeds[] = {{"Walk", 1.5f}, {"Run", 3.5f}, {"Sprint", 6.0f}};
constexpr Choice kFlySpeeds[] = {{"Slow", 8.0f}, {"Normal", 15.0f}, {"Fast", 30.0f}};
constexpr Choice kHeights[] = {{"8 m", 8}, {"20 m", 20}, {"40 m", 40}, {"100 m", 100}, {"250 m", 250}};
constexpr Choice kTilts[] = {{"Level", 0}, {"A little down", -15}, {"Down", -35}, {"Steeply down", -60}};
struct LookKind {
    const char *name, *id, *about;
};
constexpr LookKind kLooks[] = {{"Ahead", "ahead", "Where it's going."},
                               {"At a spot", "spot", "Keeps one spot in the middle. Drag the eye onto it."},
                               {"Side to side", "sides", "Ahead, sweeping slowly to one side and the other."},
                               {"All around", "around", "Slowly all the way round while it flies."}};
constexpr int kLookSpot = 1;
template <typename T, size_t N>
constexpr int size(const T (&)[N]) {
    return static_cast<int>(N);
}

struct Plan {
    route::Shape shape;
    // Every kind's choices are kept while another one is looked at.
    int vehicle = -1, style = 1, driveSpeed = 1, walkSpeed = 0, flySpeed = 1, height = 2, endHeight = -1, look = 0, tilt = 1, weather = -1;
    bool lean = true, streets[3] = {true, false, false}, roundTrip = false;
    route::Spot eye;
    bool hasEye = false;
    std::vector<route::Line> past;  // for undo
    // What that makes.
    route::Route made;
    std::string name;
    bool stale = true;
    std::string saved;    // what it was saved as, until something changes
    bool saving = false;  // asked for, not yet heard back
    int savedCount = 0;
    bool trying = false;  // the menu comes back to it
    // The mouse.
    int dragging = -1;  // a point, or kEye
    route::Line before;
    Drag sheet;
    ULONGLONG openedAt = 0;
};
constexpr int kEye = 1000;
inline Plan g_plan;

inline route::Kind kindNow() { return g_plan.shape.kind; }
inline bool flying() { return kindNow() == route::Kind::Fly; }
inline const char* wordFor(route::Kind k) { return k == route::Kind::Drive ? "drive" : k == route::Kind::Walk ? "walk" : "flight"; }
inline float planSpeed() {
    const Plan& p = g_plan;
    return kindNow() == route::Kind::Drive ? kDriveSpeeds[p.driveSpeed].value : kindNow() == route::Kind::Walk ? kWalkSpeeds[p.walkSpeed].value : kFlySpeeds[p.flySpeed].value;
}

inline void planChanged() {
    g_plan.stale = true;
    g_plan.saved.clear();
}
inline void remember() {
    std::vector<route::Line>& past = g_plan.past;
    past.push_back(g_plan.shape.points);
    if (past.size() > 50) past.erase(past.begin());
}

inline std::string regionAt(route::Spot p) {
    const route::Spot at = route::toGame(p);
    double nearest = 1e18;
    std::string out;
    for (const hudlink::Place& place : hudlink::g_places) {
        const double d = std::hypot(place.x - at.x, place.y - at.y);
        if (d < nearest) nearest = d, out = place.group;
    }
    return out;
}
// "Vice City to Ocean Beach drive", as the app would call it.
inline std::string nameOfPlan() {
    const route::Line& points = g_plan.shape.points;
    if (points.empty()) return std::string();
    const std::string from = regionAt(points.front()), to = regionAt(points.back());
    const std::string where = from.empty() || to.empty() || from == to ? (!from.empty() ? from : !to.empty() ? to : "Map") : from + " to " + to;
    return where + " " + wordFor(kindNow());
}

inline void refreshPlan() {
    Plan& p = g_plan;
    if (!p.stale) return;
    p.stale = false;
    p.shape.streets = p.streets[static_cast<int>(kindNow())];
    p.shape.roundTrip = p.roundTrip;
    p.made = route::plan(p.shape);
    p.name = nameOfPlan();
}

// What stops it from being saved or tried, or nothing.
inline std::string planProblem() {
    const Plan& p = g_plan;
    if (p.shape.points.empty()) return kindNow() == route::Kind::Drive ? "Click a road for the start" : "Click the map for the start";
    if (p.shape.points.size() == 1) return "Now click where it goes next";
    if (p.made.cutOff >= 0) return "No road leads to point " + std::to_string(p.made.cutOff + 1);
    return std::string();
}

inline std::string planned() {
    const size_t n = g_plan.shape.points.size();
    return n == 0 ? "" : n == 1 ? "1 point" : std::to_string(n) + " points";
}

// The whole route on screen, or where the player is when there's none yet.
inline void showPlan(bool atOnce = false) {
    refreshPlan();
    double left = 1e9, right = -1e9, top = 1e9, bottom = -1e9;
    const auto take = [&](route::Spot s) { left = std::min(left, s.x), right = std::max(right, s.x), top = std::min(top, s.y), bottom = std::max(bottom, s.y); };
    for (const route::Line& leg : g_plan.made.legs)
        for (const route::Spot s : leg) take(s);
    for (const route::Spot s : g_plan.shape.points) take(s);
    if (flying() && g_plan.look == kLookSpot && g_plan.hasEye) take(g_plan.eye);
    if (left > right) {
        const Entity player = PLAYER::PLAYER_PED_ID();
        const Vector3 at = player.valid() ? ENTITY::GET_ENTITY_COORDS(player, FALSE) : Vector3{};
        lookAt(mapX(at.x), mapY(at.y), 0.95f);
    } else {
        const float w = std::min(850.0f, draw::g_wide - 704) - 130, h = 788 - 230;
        const float fits = std::min(w / static_cast<float>(std::max(40.0, right - left)), h / static_cast<float>(std::max(40.0, bottom - top)));
        lookAt(static_cast<float>(left + right) / 2, static_cast<float>(top + bottom) / 2, std::min(fits, 1.6f));
    }
    if (atOnce) m.mapZoom = 0;
}

inline void openPlan() {
    if (!route::ready()) {
        std::string text;
        if (!files::read(hudlink::g_folder + "roads.txt", text) || !route::load(text)) return say("Open VIceBench once to load the map's roads");
    }
    Plan& p = g_plan;
    p.savedCount = g_state.planned;
    p.trying = p.saving = false;
    p.dragging = -1;
    if (p.vehicle < 0 || p.vehicle >= static_cast<int>(hudlink::g_vehicles.size())) {
        // The one they're in, and otherwise the app's own first choice.
        const Entity player = PLAYER::PLAYER_PED_ID();
        const Entity car = player.valid() ? actions::driving(player) : Entity{};
        const uint64_t model = car.valid() ? actions::modelOf(car) : 0;
        p.vehicle = hudlink::g_vehicles.empty() ? -1 : 0;
        for (size_t i = 0; i < hudlink::g_vehicles.size(); ++i) {
            if (hudlink::g_vehicles[i].name == "Sultan" && p.vehicle == 0) p.vehicle = static_cast<int>(i);
            if (model && hudlink::g_vehicles[i].key == model) p.vehicle = static_cast<int>(i), i = hudlink::g_vehicles.size() - 1;
        }
    }
    m.row = 0;
    m.query.clear();
    p.openedAt = GetTickCount64();
    turnTo(View::Plan);
    showPlan(true);
}
// The menu was opened again after trying a route: true to go back to it.
inline bool planBack() {
    if (!g_plan.trying || g_state.recording || g_state.pending != Pending::None) return false;
    g_plan.trying = false;
    m.row = 0;
    showPlan(true);
    return true;
}

// ---- Points -----------------------------------------------------------------
// Where a click at `at` puts a point: a drive's are on a road. False when
// there's none near.
inline bool settle(route::Spot at, route::Spot& out) {
    at.x = std::clamp(at.x, 0.0, route::kMapWide), at.y = std::clamp(at.y, 0.0, route::kMapHigh);
    if (kindNow() == route::Kind::Drive) return route::nearestRoad(at, out);
    out = at;
    return true;
}
inline bool addPoint(route::Spot at, int where = -1) {
    route::Spot spot;
    if (!settle(at, spot)) return say("There's no road within 120 m of there"), false;
    route::Line& points = g_plan.shape.points;
    if (where < 0 && !points.empty() && route::metresBetween(points.back(), spot) < 5) return false;
    if (points.size() >= 60) return say("That's as many points as a route can have"), false;
    remember();
    points.insert(where < 0 ? points.end() : points.begin() + where, spot);
    planChanged();
    return true;
}
inline void removePoint(int i) {
    remember();
    g_plan.shape.points.erase(g_plan.shape.points.begin() + i);
    planChanged();
}
inline void undoPoint() {
    if (g_plan.past.empty()) return;
    g_plan.shape.points = g_plan.past.back();
    g_plan.past.pop_back();
    planChanged();
    // They may be from before it was a drive.
    if (kindNow() == route::Kind::Drive)
        for (route::Spot& p : g_plan.shape.points) route::nearestRoad(p, p);
}
inline void clearPlan() {
    if (g_plan.shape.points.empty()) return;
    remember();
    g_plan.shape.points.clear();
    g_plan.hasEye = false;
    if (g_plan.look == kLookSpot) g_plan.look = 0;
    planChanged();
}
inline void addHere() {
    const Entity player = PLAYER::PLAYER_PED_ID();
    if (!player.valid()) return;
    const Vector3 at = ENTITY::GET_ENTITY_COORDS(player, FALSE);
    if (addPoint(route::toMap(at.x, at.y))) showPlan();
}
inline void planPlace(const hudlink::Place& place) {
    addPoint(route::toMap(place.x, place.y));
    m.mapZoom = 0;
    showPlan(true);
}
inline void planVehicle(int index) {
    g_plan.vehicle = index;
    planChanged();
    showPlan(true);
}
inline void planKind(int k) {
    const route::Kind kind = static_cast<route::Kind>(wrap(k, 3));
    if (kind == kindNow()) return;
    g_plan.shape.kind = kind;
    if (kind == route::Kind::Drive)
        for (route::Spot& p : g_plan.shape.points) route::nearestRoad(p, p);
    m.row = 0;
    g_moving.settled = false;
    planChanged();
}
inline void setLook(int look) {
    Plan& p = g_plan;
    p.look = wrap(look, size(kLooks));
    if (p.look == kLookSpot && !p.hasEye) {
        // In the middle of the route, to be dragged where it belongs.
        route::Spot sum;
        for (const route::Spot s : p.shape.points) sum.x += s.x, sum.y += s.y;
        const double n = static_cast<double>(p.shape.points.size());
        p.eye = n > 0 ? route::Spot{sum.x / n, sum.y / n} : route::Spot{m.toX, m.toY};
        p.hasEye = true;
    }
    planChanged();
}

// ---- Trying and saving --------------------------------------------------------
inline std::string planRequest() {
    const Plan& p = g_plan;
    char line[200];
    std::string out = std::string("kind=") + (kindNow() == route::Kind::Drive ? "drive" : kindNow() == route::Kind::Walk ? "walk" : "fly") + "\nname=" + p.name + "\npath=";
    for (const route::Spot s : p.made.path) {
        snprintf(line, sizeof line, "%.2f,%.2f ", s.x, s.y);
        out += line;
    }
    snprintf(line, sizeof line, "\nspeed=%.1f\n", planSpeed());
    out += line;
    if (p.weather >= 0) out += std::string("weather=") + kWeather[p.weather].id + "\n";
    if (kindNow() == route::Kind::Drive && p.vehicle >= 0) {
        snprintf(line, sizeof line, "style=%s\nvehicle=%llu\n", autodrive::kStyles[p.style].name,
                 static_cast<unsigned long long>(hudlink::g_vehicles[static_cast<size_t>(p.vehicle)].key));
        out += line;
    }
    if (flying()) {
        snprintf(line, sizeof line, "height=%.0f\nend_height=%.0f\ntilt=%.0f\nlook=%s\nlean=%d\n", kHeights[p.height].value,
                 kHeights[p.endHeight < 0 ? p.height : p.endHeight].value, kTilts[p.tilt].value, kLooks[p.look].id, p.lean && p.look == 0 ? 1 : 0);
        out += line;
        if (p.look == kLookSpot) {
            const route::Spot eye = route::toGame(p.eye);
            snprintf(line, sizeof line, "spot=%.2f,%.2f\n", eye.x, eye.y);
            out += line;
        }
    }
    return out;
}
inline void tryPlan() {
    refreshPlan();
    if (const std::string why = planProblem(); !why.empty()) return say(why);
    if (!needsApp()) return;
    if (g_plan.weather >= 0) actions::setWeather(kWeather[g_plan.weather].id, true);
    if (fly::active()) {
        fly::g.wanted = false;
        fly::leave();
    }
    hudlink::ask("try_plan", planRequest());
    close();
    g_plan.trying = true;
    say(flying() ? "Measuring the ground first, then it flies. F10 ends it." : "Taking you to the start. Steer to take over.");
}
inline void savePlan() {
    refreshPlan();
    if (const std::string why = planProblem(); !why.empty()) return say(why);
    if (g_plan.saving || !needsApp()) return;
    // The same button once it's saved: the app copies it as a file.
    if (!g_plan.saved.empty()) return hudlink::ask("share");
    g_plan.saving = true;
    g_plan.savedCount = g_state.planned;
    hudlink::ask("plan", planRequest());
}

// ---- Rows -------------------------------------------------------------------
template <size_t N>
Row chooses(const char* icon, const char* label, const char* about, const Choice (&all)[N], int& at) {
    const auto step = [&at](int d) {
        at = wrap(at + d, static_cast<int>(N));
        planChanged();
    };
    return {icon, label, about, all[at].name, {}, step, {}};
}
inline Row switches(const char* icon, const char* label, const char* about, bool& on) {
    const auto flip = [&on] {
        on = !on;
        planChanged();
    };
    return {icon, label, about, "", flip, [flip](int) { flip(); }, {}, false, -1, on ? 1 : 0};
}
inline std::vector<Row> planRows() {
    Plan& p = g_plan;
    std::vector<Row> out;
    if (kindNow() == route::Kind::Drive) {
        const int vehicles = static_cast<int>(hudlink::g_vehicles.size());
        if (vehicles > 0) {
            const auto step = [&p, vehicles](int d) {
                p.vehicle = wrap(p.vehicle + d, vehicles);
                planChanged();
            };
            out.push_back({"vehicle", "Vehicle", "What it's driven in. It's waiting at the start of every run.", hudlink::g_vehicles[static_cast<size_t>(p.vehicle)].name, {}, step,
                           [] { openList(View::Vehicles, true); m.at = g_plan.vehicle; }});
        }
        out.push_back({"drive", "Driving style",
                       p.style == 0   ? "Keeps to its lane and stops at red lights: the most repeatable."
                       : p.style == 1 ? "Goes around traffic and runs red lights."
                                      : "Flat out, through anything that isn't a wall.",
                       autodrive::kStyles[p.style].name, {},
                       [&p](int d) {
                           p.style = wrap(p.style + d, autodrive::kStyleCount);
                           planChanged();
                       },
                       {}});
        out.push_back(chooses("speed", "Speed", "The fastest he may go. Corners and traffic slow him down.", kDriveSpeeds, p.driveSpeed));
    } else if (kindNow() == route::Kind::Walk) {
        out.push_back(chooses("speed", "Speed", "How fast you go.", kWalkSpeeds, p.walkSpeed));
    } else {
        out.push_back(chooses("height", "Height", "Above the ground. It climbs over anything in the way.", kHeights, p.height));
        const auto step = [&p](int d) {
            p.endHeight = wrap(p.endHeight + 1 + d, size(kHeights) + 1) - 1;
            planChanged();
        };
        out.push_back({"climb", "Ends at", "Climbs or comes down all the way to this height.", p.endHeight < 0 ? "Same height" : kHeights[p.endHeight].name, {}, step, {}});
        out.push_back(chooses("speed", "Speed", "30, 55 or 110 km/h.", kFlySpeeds, p.flySpeed));
        out.push_back({"look", "Camera looks", kLooks[p.look].about, kLooks[p.look].name, {}, [&p](int d) { setLook(p.look + d); }, {}});
        if (p.look != kLookSpot) out.push_back(chooses("tilt", "Tilt", "How far down it looks.", kTilts, p.tilt));
        if (p.look == 0) out.push_back(switches("lean", "Lean into turns", "Tips a little into every turn, as a drone does.", p.lean));
    }
    if (kindNow() != route::Kind::Drive)
        out.push_back(switches("streets", "Follow the streets",
                               flying() ? "Off, it flies a smooth curve through your points." : "Off, the game finds the shortest way between your points.",
                               p.streets[static_cast<int>(kindNow())]));
    out.push_back({"weather", "Weather", "What every run starts with.", p.weather < 0 ? "As it is" : kWeather[p.weather].name, {},
                   [&p](int d) {
                       p.weather = wrap(p.weather + 1 + d, kWeatherCount + 1) - 1;
                       planChanged();
                   },
                   {}});
    out.push_back(switches("loop", "End where it starts", "Comes back round, so a long run goes on without a cut.", p.roundTrip));
    return out;
}

inline void planKey(int k) {
    if (k != 'W' && k != 'A' && k != 'S' && k != 'D') {
        if (k == 'Q' || k == VK_GAMEPAD_LEFT_SHOULDER) return planKind(static_cast<int>(kindNow()) - 1);
        if (k == 'E' || k == VK_GAMEPAD_RIGHT_SHOULDER) return planKind(static_cast<int>(kindNow()) + 1);
    }
    k = asArrow(k);
    const std::vector<Row> all = planRows();
    const int n = static_cast<int>(all.size());
    m.row = std::clamp(m.row, 0, n - 1);
    const Row row = all[static_cast<size_t>(m.row)];
    if (back(k)) {
        g_letGo = k;
        m.row = 0;
        turnTo(View::Menu);
    } else if (up(k)) m.row = wrap(m.row - 1, n);
    else if (down(k)) m.row = wrap(m.row + 1, n);
    else if (left(k) || right(k)) row.step(left(k) ? -1 : 1);
    else if (enter(k)) addHere();
    else if (k == VK_SPACE && row.list) row.list();
    else if (k == VK_BACK) undoPoint();
    else if (k == VK_DELETE) clearPlan();
    else if (k == VK_TAB) showPlan();
    else if (k == 'P' || k == VK_GAMEPAD_VIEW) {
        if (hudlink::g_places.empty()) return say("Open VIceBench once to load the places");
        openList(View::Places, true);
    } else if (k == 'T' || k == VK_GAMEPAD_X) g_letGo = k, tryPlan();
    else if (k == 'F' || k == VK_GAMEPAD_Y) savePlan();
}

// ---- Drawing ------------------------------------------------------------------
// The overlay has no lines, so one is a row of dots close enough to be one:
// a dark one underneath, so it stands out on any road.
inline void drawLine(const Sheet& s, const route::Line& line, const char* picture, float wide, float gap, float opacity = 1.0f) {
    float over = 0;  // how far past the last corner the next one is
    for (size_t i = 1; i < line.size(); ++i) {
        const float ax = s.X(line[i - 1].x), ay = s.Y(line[i - 1].y), bx = s.X(line[i].x), by = s.Y(line[i].y);
        const float length = std::hypot(bx - ax, by - ay);
        // None of it is on screen.
        if (std::max(ax, bx) < s.x0 || std::min(ax, bx) > s.x1 || std::max(ay, by) < s.y0 || std::min(ay, by) > s.y1) {
            over = 0;
            continue;
        }
        float at = over;
        for (; at < length; at += gap) {
            const float px = ax + (bx - ax) * at / length, py = ay + (by - ay) * at / length;
            if (s.shows(px, py, wide / 2)) draw::picture(picture, px - wide / 2, py - wide / 2, wide, wide, opacity);
        }
        over = at - length;
    }
}

// How far the pointer is from the line, on the screen.
inline float offLine(const Sheet& s, const route::Line& line) {
    float nearest = 1e9f;
    for (size_t i = 1; i < line.size(); ++i) {
        const float ax = s.X(line[i - 1].x), ay = s.Y(line[i - 1].y), dx = s.X(line[i].x) - ax, dy = s.Y(line[i].y) - ay;
        const float square = dx * dx + dy * dy;
        const float k = square > 0 ? std::clamp(((g_mouseX - ax) * dx + (g_mouseY - ay) * dy) / square, 0.0f, 1.0f) : 0;
        nearest = std::min(nearest, std::hypot(ax + dx * k - g_mouseX, ay + dy * k - g_mouseY));
    }
    return nearest;
}
// Between which two points somewhere on the line belongs: where it adds the
// least to the way.
inline int between(route::Spot at) {
    const route::Line& p = g_plan.shape.points;
    int best = static_cast<int>(p.size());
    double least = 1e18;
    for (size_t i = 1; i < p.size() + (g_plan.roundTrip ? 1 : 0); ++i) {
        const route::Spot a = p[i - 1], b = p[i % p.size()];
        const double more = route::metresBetween(a, at) + route::metresBetween(at, b) - route::metresBetween(a, b);
        if (more < least) least = more, best = static_cast<int>(i);
    }
    return best;
}

inline void drawPlanMap(float x, float y, float w, float h) {
    Plan& p = g_plan;
    const Sheet s = drawSheet(x, y, w, h, 60);
    const float bar = y + h - 104;
    route::Line& points = p.shape.points;
    const bool onButtons = over(x + w - 66, y + 22, 44, 148);
    const bool onMap = over(s.x0, s.y0, s.x1 - s.x0, s.y1 - s.y0) && !over(x + 22, bar, w - 44, 82) && !onButtons;
    const route::Spot under{(g_mouseX - s.left) / s.zoom, (g_mouseY - s.top) / s.zoom};
    const bool watching = flying() && p.look == kLookSpot && p.hasEye;

    // A point or the eye that's being moved goes along first, so what's drawn
    // is where it is now.
    if (p.dragging >= 0 && g_mouse.down) {
        route::Spot to;
        if (p.dragging == kEye) p.eye = {std::clamp(under.x, 0.0, route::kMapWide), std::clamp(under.y, 0.0, route::kMapHigh)}, p.saved.clear();
        else if (p.dragging < static_cast<int>(points.size()) && settle(under, to) && route::metresBetween(to, points[static_cast<size_t>(p.dragging)]) > 0.5) {
            points[static_cast<size_t>(p.dragging)] = to;
            planChanged();
        }
    } else if (p.dragging >= 0) {
        if (p.dragging != kEye) {
            const route::Line now = points;
            points = p.before;
            remember();
            points = now;
        }
        p.dragging = -1;
    }
    refreshPlan();

    const bool loose = kindNow() == route::Kind::Walk && !p.shape.streets;
    for (const route::Line& leg : p.made.legs) drawLine(s, leg, "line-edge", 13, 5);
    for (const route::Line& leg : p.made.legs) drawLine(s, leg, "line", 6.5f, loose ? 13 : 2.6f);

    const Entity player = PLAYER::PLAYER_PED_ID();
    if (player.valid()) drawYou(s, ENTITY::GET_ENTITY_COORDS(player, FALSE));

    // Something travels along it, so it's plain which way it goes.
    if (p.dragging < 0 && p.made.metres > 0) {
        const double took = std::clamp(p.made.metres / 700.0, 4.0, 10.0) * 1000;
        double goal = p.made.metres * std::fmod(static_cast<double>(GetTickCount64() - p.openedAt), took) / took;
        for (const route::Line& leg : p.made.legs) {
            for (size_t i = 1; i < leg.size() && goal >= 0; ++i) {
                const double length = route::metresBetween(leg[i - 1], leg[i]);
                if (goal <= length && length > 0) {
                    const float px = s.X(leg[i - 1].x + (leg[i].x - leg[i - 1].x) * goal / length), py = s.Y(leg[i - 1].y + (leg[i].y - leg[i - 1].y) * goal / length);
                    if (watching && s.shows(px, py, 10)) {
                        // The camera's line of sight.
                        const float ex = s.X(p.eye.x), ey = s.Y(p.eye.y), away = std::hypot(ex - px, ey - py);
                        for (float at = 16; at < away - 22; at += 12) {
                            const float sx = px + (ex - px) * at / away, sy = py + (ey - py) * at / away;
                            if (s.shows(sx, sy, 6)) draw::picture("line-soft", sx - 2.5f, sy - 2.5f, 5, 5, 0.8f);
                        }
                    }
                    if (s.shows(px, py, 10)) draw::picture("mover", px - 10, py - 10, 20, 20);
                    goal = -1;
                } else goal -= length;
            }
            if (goal < 0) break;
        }
    }

    int closest = -1;
    if (onMap && p.dragging < 0) {
        float nearest = 20;
        if (watching && std::hypot(s.X(p.eye.x) - g_mouseX, s.Y(p.eye.y) - g_mouseY) < 22) closest = kEye, nearest = 0;
        for (size_t i = 0; i < points.size(); ++i) {
            const float d = std::hypot(s.X(points[i].x) - g_mouseX, s.Y(points[i].y) - g_mouseY);
            if (d < nearest) nearest = d, closest = static_cast<int>(i);
        }
    }
    float off = 1e9f;
    if (onMap && closest < 0 && p.dragging < 0 && !loose)
        for (const route::Line& leg : p.made.legs) off = std::min(off, offLine(s, leg));
    const bool onLine = off < 9;

    const int lit = p.dragging >= 0 ? p.dragging : closest;
    const int last = static_cast<int>(points.size()) - 1;
    for (int i = last; i >= 0; --i) {  // the start on top, where a loop ends on it
        const float px = s.X(points[static_cast<size_t>(i)].x), py = s.Y(points[static_cast<size_t>(i)].y);
        if (!s.shows(px, py, 12)) continue;
        if (i == lit) draw::picture("point-on", px - 26, py - 26, 52, 52);
        draw::picture(i == 0 ? "point-start" : i == last && !p.roundTrip ? "point-end" : "point", px - 19, py - 19, 38, 38);
        draw::text(std::to_string(i + 1), px, py, i < 9 ? 15.0f : 13.0f, kInk, Weight::Bold, draw::kCentre);
    }
    if (watching) {
        const float px = s.X(p.eye.x), py = s.Y(p.eye.y);
        if (s.shows(px, py, 14)) {
            if (lit == kEye) draw::picture("point-on", px - 28, py - 28, 56, 56);
            draw::picture("eye", px - 21, py - 21, 42, 42);
        }
    }

    // Where a click would put one.
    if (onMap && closest < 0 && p.dragging < 0 && !p.sheet.moved && !g_mouse.down) {
        route::Spot to;
        if (onLine) tip("Click to add a point here", x, w, y);
        else if (!settle(under, to)) tip("No road here", x, w, y);
        else if (kindNow() == route::Kind::Drive && s.zoom > 0.4f) draw::picture("point", s.X(to.x) - 11, s.Y(to.y) - 11, 22, 22, 0.55f);
    } else if (closest >= 0) {
        tip(closest == kEye ? "What the camera watches. Drag it." : "Drag to move, right click to remove", x, w, y);
    }

    if (g_mouse.click && closest >= 0) {
        p.dragging = closest;
        p.before = points;
        p.sheet.pressed = false;
    }
    const bool clicked = dragSheet(p.sheet, s, g_mouse.click && onMap && closest < 0);
    if (clicked && onMap && closest < 0) addPoint(under, onLine ? between(under) : -1);
    if (g_mouse.back && closest >= 0 && closest != kEye) removePoint(closest);
    if (onMap && g_mouse.wheel != 0) zoomSheet(s, std::pow(1.35f, static_cast<float>(g_mouse.wheel)), g_mouseX, g_mouseY);

    if (g_mouse.on && draw::extras().imagePart) {
        sheetButton(x + w - 66, y + 22, "+", [s] { zoomSheet(s, 1.6f, s.midX, s.midY); });
        sheetButton(x + w - 66, y + 74, "\xE2\x88\x92", [s] { zoomSheet(s, 1 / 1.6f, s.midX, s.midY); });
        sheetButton(x + w - 66, y + 126, "", [] { showPlan(); });
        draw::picture("icon-route-on", x + w - 57, y + 135, 26, 26);
        if (over(x + w - 66, y + 126, 44, 44)) tip("Show the whole route", x, w, y);
    }

    // What it comes to, and what to do with it.
    draw::picture("map-bar", x + 22, bar, w - 44, 82);
    const std::string problem = planProblem();
    const float room = w - 44 - 28 - 388;
    draw::text(draw::fit(!p.saved.empty() ? p.saved : p.name.empty() ? "Your route" : p.name, room, 21, Weight::Bold), x + 50, bar + 31, 21, kWhite, Weight::Bold);
    std::string about = problem;
    if (about.empty()) {
        const double seconds = p.made.metres / planSpeed();
        about = p.made.metres < 950 ? fmt("%.0f m, ", std::round(p.made.metres / 10) * 10) : fmt("%.1f km, ", p.made.metres / 1000);
        about += seconds < 90 ? fmt("about %.0f seconds", std::max(1.0, std::round(seconds))) : fmt("about %.0f minutes", std::round(seconds / 60));
        if (!p.saved.empty()) about = "Saved, " + about;
    }
    draw::text(draw::fit(about, room, 15), x + 50, bar + 58, 15, problem.empty() ? (p.saved.empty() ? kSoft : draw::kGood) : kAmber);
    const auto button = [&](float bx, const char* picture, const std::string& label, const char* key, uint32_t color, bool ready, std::function<void()> act) {
        const bool on = over(bx, bar + 14, 172, 54);
        draw::picture(picture, bx, bar + 14, 172, 54, !ready ? 0.35f : on && g_mouse.down ? 0.72f : on || !g_mouse.on ? 1.0f : 0.88f);
        draw::text((g_mouse.on ? "" : std::string(key) + "  ") + label, bx + 86, bar + 41, 17, ready ? color : kSoft, Weight::Bold, draw::kCentre);
        hot(bx, bar + 14, 172, 54, std::move(act));
    };
    button(x + w - 390, "button-soft", "Try it now", "T", kWhite, problem.empty(), [] { tryPlan(); });
    button(x + w - 208, "button", p.saving ? "Saving" : !p.saved.empty() ? "Share it" : "Save scene", "F", kInk, problem.empty() && !p.saving, [] { savePlan(); });
}

inline void drawPlan() {
    Plan& p = g_plan;
    if (p.saving && g_state.planned != p.savedCount) {
        p.saving = false;
        p.saved = g_state.plannedName;
    }
    // The app said no, and why, at the top of the screen.
    static ULONGLONG asked = 0;
    if (!p.saving) asked = GetTickCount64();
    else if (GetTickCount64() - asked > 5000) p.saving = false;

    draw::picture("shade-left", 0, 0, draw::g_wide * 1.4f, draw::kHigh);
    const float whole = draw::g_alpha, in = since(m.turnedAt, 160), x = 64 + 14 * (1 - in);
    draw::g_alpha = whole * in;
    draw::picture("left", x, 67, 22, 22);
    hot(x - 14, 48, 300, 60, [] { m.row = 0; turnTo(View::Menu); });
    closeButton(x + 460, 58, [] { close(); });
    draw::text("Plan a route", x + 34, 78, 27, kWhite, Weight::Bold);

    draw::picture("segments", x, 116, 500, 54);
    static const char* const kKinds[] = {"Drive", "Walk", "Fly"};
    static float slides = -1;
    const float slot = 5 + static_cast<float>(kindNow()) * 164;
    if (slides < 0) slides = slot;
    ease(slides, slot);
    draw::picture("segment", x + slides, 121, 162, 44);
    for (int i = 0; i < 3; ++i) {
        const float at = x + 5 + static_cast<float>(i) * 164;
        const bool on = i == static_cast<int>(kindNow());
        draw::text(kKinds[i], at + 81, 143, 18, on ? kInk : over(at, 116, 164, 54) ? kWhite : kSoft, Weight::Bold, draw::kCentre);
        hot(at, 116, 164, 54, [i] { planKind(i); });
    }

    const std::vector<Row> all = planRows();
    m.row = std::clamp(m.row, 0, static_cast<int>(all.size()) - 1);
    float y = drawRows(all, x, 186, 46) + 18;
    draw::text(draw::fit(all[static_cast<size_t>(m.row)].about, 510, 15), x, y, 15, kSoft);

    // Keys, and buttons for the mouse.
    y = std::max(y + 44, 742.0f);
    const auto keyFor = [&](const char* name, const std::string& does, float at, float row, std::function<void()> act) {
        const float end = draw::key(name, does, at, row);
        if (g_mouse.on && act) hot(at, row - 20, end - at - 14, 40, std::move(act));
        return end;
    };
    float at = x;
    if (g_mouse.on) {
        at = keyFor("Click", "Add a point", at, y, {});
        at = keyFor("Drag", "Move it", at, y, {});
        keyFor("Right click", "Remove", at, y, {});
    } else {
        at = keyFor("Enter", "Add where you stand", at, y, {});
        at = keyFor("Q", "", at, y, {}) - 18;
        keyFor("E", "Drive, walk, fly", at, y, {});
    }
    y += 42;
    at = keyFor("P", "Add a place", x, y, [] { planKey('P'); });
    at = keyFor("Backspace", "Undo", at, y, [] { undoPoint(); });
    if (g_mouse.on) keyFor("Enter", "Where you stand", at, y, [] { addHere(); });
    else if (all[static_cast<size_t>(m.row)].list) keyFor("Space", "All vehicles", at, y, {});
    y += 42;
    at = keyFor("Del", "Start over", x, y, [] { clearPlan(); });
    at = keyFor("Tab", "Show all of it", at, y, [] { showPlan(); });
    keyFor("Esc", "Back", at, y, [] { m.row = 0; turnTo(View::Menu); });

    const float w = std::min(850.0f, draw::g_wide - 64 - 640);
    if (w > 380) {
        drawPlanMap(draw::g_wide - 64 - w, 56, w, 788);
        draw::text("Map: gtadb.org, CC BY 4.0, recolored", draw::g_wide - 64, 866, 13, kSoft, Weight::Medium, draw::kRight);
    }
    draw::g_alpha = whole;
}

}  // namespace hud
