// The map's geometry: which way the roads go, and the line a planned route
// follows. No game and no drawing in here.
//
// The app's planner has the same (roads.ts and geo.ts in
// frontend/src/tabs/scenes/planner), step for step, so a route is the same one
// wherever it's planned. test/routes.txt holds the two to each other.
//
// Everything is in pixels of the map picture until toGame. One is 6 metres.
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <limits>
#include <map>
#include <string>
#include <utility>
#include <vector>

namespace route {

struct Spot {
    double x = 0, y = 0;
};
using Line = std::vector<Spot>;

constexpr double kMetres = 6;
constexpr double kMapWide = 2453, kMapHigh = 3150;
constexpr double kRoadReach = 120;  // the furthest from a road the driver still accepts a place

inline Spot toGame(Spot p) { return {p.x * kMetres - 10800, 9900 - p.y * kMetres}; }
inline Spot toMap(double x, double y) { return {(x + 10800) / kMetres, (9900 - y) / kMetres}; }
inline double metresBetween(Spot a, Spot b) { return std::hypot(a.x - b.x, a.y - b.y) * kMetres; }
inline double lengthOf(const Line& line) {
    double sum = 0;
    for (size_t i = 1; i < line.size(); ++i) sum += metresBetween(line[i - 1], line[i]);
    return sum;
}

// ---- Roads ------------------------------------------------------------------
// Square roots only, no hypot or angles: those can differ in the last digit
// from one language to the next.
struct Road {
    Line points;
    double length = 0;
    bool oneWay = false;   // only from its start to its end
    int from = 0, to = 0;  // the junctions there
    Spot leaves, arrives;  // which way it goes, as unit vectors, forwards
};

struct Network {
    std::vector<Road> roads;
    // For each junction the roads that can be taken from it: twice the road's
    // number, plus one for taking it backwards.
    std::vector<std::vector<int>> exits;
};
inline Network g_net;

inline bool ready() { return !g_net.roads.empty(); }

inline double apart(Spot a, Spot b) { return std::sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)); }

inline Spot heading(Spot a, Spot b) {
    const double far = apart(a, b);
    return far == 0 ? Spot{} : Spot{(b.x - a.x) / far, (b.y - a.y) / far};
}

inline Line backwards(Line line) {
    std::reverse(line.begin(), line.end());
    return line;
}

// Which way a road sets off: measured a few pixels in, because its first point
// can be a step to the side.
inline Spot setsOff(const Line& points) {
    double passed = 0;
    for (size_t i = 1; i < points.size(); ++i) {
        passed += apart(points[i - 1], points[i]);
        if (passed >= 6 || i + 1 == points.size()) return heading(points[0], points[i]);
    }
    return {};
}

// The text of roads.txt (tools/map-roads/roads.py says what's in it).
inline bool load(const std::string& text) {
    Network net;
    std::map<std::pair<double, double>, int> junctions;
    const auto junction = [&](Spot p) {
        const auto [it, fresh] = junctions.try_emplace({p.x, p.y}, static_cast<int>(net.exits.size()));
        if (fresh) net.exits.emplace_back();
        return it->second;
    };
    const char* at = text.c_str();
    while (*at) {
        Road road;
        if (*at == '>') road.oneWay = true, ++at;
        long x = 0, y = 0;
        while (*at && *at != '\n') {
            char* end = nullptr;
            const long dx = strtol(at, &end, 36);
            if (end == at) break;
            at = end;
            const long dy = strtol(at, &end, 36);
            if (end == at) break;
            at = end;
            while (*at == ' ' || *at == '\r') ++at;
            x += dx, y += dy;
            road.points.push_back({static_cast<double>(x) / 4, static_cast<double>(y) / 4});
        }
        while (*at && *at != '\n') ++at;
        if (*at) ++at;
        if (road.points.size() < 2) continue;
        for (size_t i = 1; i < road.points.size(); ++i) road.length += apart(road.points[i - 1], road.points[i]);
        const Spot back = setsOff(backwards(road.points));
        road.leaves = setsOff(road.points);
        road.arrives = {-back.x, -back.y};
        road.from = junction(road.points.front());
        road.to = junction(road.points.back());
        const int n = static_cast<int>(net.roads.size());
        net.exits[static_cast<size_t>(road.from)].push_back(2 * n);
        net.exits[static_cast<size_t>(road.to)].push_back(2 * n + 1);
        net.roads.push_back(std::move(road));
    }
    if (net.roads.empty()) return false;
    g_net = std::move(net);
    return true;
}

// A place on a road.
struct Place {
    int road = 0, piece = 0;  // from points[piece] to the next
    Spot at;
    double along = 0;  // how far along the road
    double off = 0;    // how far from where it was asked for
};

inline Place nearest(Spot p) {
    Place best;
    double closest = std::numeric_limits<double>::infinity();
    for (size_t n = 0; n < g_net.roads.size(); ++n) {
        const Line& points = g_net.roads[n].points;
        double along = 0;
        for (size_t i = 0; i + 1 < points.size(); ++i) {
            const Spot a = points[i], b = points[i + 1];
            const double dx = b.x - a.x, dy = b.y - a.y, square = dx * dx + dy * dy;
            const double k = square == 0 ? 0 : std::min(1.0, std::max(0.0, ((p.x - a.x) * dx + (p.y - a.y) * dy) / square));
            const Spot at{a.x + dx * k, a.y + dy * k};
            const double d = (at.x - p.x) * (at.x - p.x) + (at.y - p.y) * (at.y - p.y), length = std::sqrt(square);
            if (d < closest) {
                closest = d;
                best = {static_cast<int>(n), static_cast<int>(i), at, along + length * k, 0};
            }
            along += length;
        }
    }
    best.off = std::sqrt(closest);
    return best;
}

// The nearest place on a road to `p`. False when there's none within reach.
inline bool nearestRoad(Spot p, Spot& out) {
    if (!ready()) return false;
    const Place place = nearest(p);
    if (place.off > kRoadReach / kMetres) return false;
    out = place.at;
    return true;
}

struct Way {
    Line line;
    // Places on the way that leave no doubt which road is meant: in the middle
    // of a stretch, never at a junction.
    Line middles;
    bool joined = true;  // false when no road joins the two
};

inline void addMiddles(const Line& line, Line& out) {
    constexpr double kShortest = 8, kLongest = 50;
    double total = 0;
    for (size_t i = 1; i < line.size(); ++i) total += apart(line[i - 1], line[i]);
    if (total < kShortest) return;
    const int n = static_cast<int>(std::ceil(total / kLongest));
    double passed = 0;
    int made = 0;
    for (size_t i = 1; i < line.size(); ++i) {
        const double length = apart(line[i - 1], line[i]);
        while (made < n && length > 0 && passed + length >= (total * (made + 0.5)) / n) {
            const double k = ((total * (made + 0.5)) / n - passed) / length;
            out.push_back({line[i - 1].x + (line[i].x - line[i - 1].x) * k, line[i - 1].y + (line[i].y - line[i - 1].y) * k});
            ++made;
        }
        passed += length;
    }
}

// The best way from `a` to `b` by road: short, on the right side of a highway,
// and without pointless turns. `coming` is which way it's already going at `a`.
inline Way wayAlong(Spot a, Spot b, const Spot* coming) {
    // What a pixel of the wrong side of a highway counts as, and how many
    // pixels of detour it's worth not to turn.
    constexpr double kWrongWay = 8, kTurnRound = 50, kTurnSharp = 25, kTurn = 6;
    constexpr double kNever = std::numeric_limits<double>::infinity();
    Way way;
    way.line = {a, b};
    if (!ready()) return way;
    const std::vector<Road>& roads = g_net.roads;
    const Place start = nearest(a), end = nearest(b);
    const double straight = apart(a, b);
    if (straight == 0 || straight <= start.off + end.off) return way;

    const auto roadOf = [&](int step) -> const Road& { return roads[static_cast<size_t>(step >> 1)]; };
    const auto turned = [&](const Place& p) {
        Place out = p;
        const Road& road = roads[static_cast<size_t>(p.road)];
        out.piece = static_cast<int>(road.points.size()) - 2 - p.piece;
        out.along = road.length - p.along;
        return out;
    };
    const auto price = [&](int step, double length) { return roadOf(step).oneWay && (step & 1) ? length * kWrongWay : length; };
    const auto leaves = [&](int step) {
        const Road& r = roadOf(step);
        return step & 1 ? Spot{-r.arrives.x, -r.arrives.y} : r.leaves;
    };
    const auto arrives = [&](int step) {
        const Road& r = roadOf(step);
        return step & 1 ? Spot{-r.leaves.x, -r.leaves.y} : r.arrives;
    };

    const int steps = static_cast<int>(roads.size()) * 2;
    std::vector<double> cost(static_cast<size_t>(steps) + 2, kNever);
    std::vector<int> back(static_cast<size_t>(steps) + 2, -1);
    std::vector<char> done(static_cast<size_t>(steps) + 2, 0);
    // Its own heap, the app's to the letter: which of two ways as good as each
    // other wins depends on it.
    std::vector<std::pair<double, int>> heap;
    const auto put = [&](double c, int step) {
        heap.push_back({c, step});
        size_t i = heap.size() - 1;
        while (i > 0) {
            const size_t up = (i - 1) >> 1;
            if (heap[up].first <= heap[i].first) break;
            std::swap(heap[up], heap[i]);
            i = up;
        }
    };
    const auto take = [&] {
        const int top = heap[0].second;
        const auto last = heap.back();
        heap.pop_back();
        if (heap.empty()) return top;
        heap[0] = last;
        for (size_t i = 0;;) {
            size_t down = 2 * i + 1;
            if (down >= heap.size()) break;
            if (down + 1 < heap.size() && heap[down + 1].first < heap[down].first) ++down;
            if (heap[i].first <= heap[down].first) break;
            std::swap(heap[i], heap[down]);
            i = down;
        }
        return top;
    };
    const auto reach = [&](int step, double total, int from, double left) {
        if (total >= cost[static_cast<size_t>(step)]) return;
        cost[static_cast<size_t>(step)] = total;
        back[static_cast<size_t>(step)] = from;
        put(total + left, step);
    };

    for (int dir = 0; dir < 2; ++dir) {
        const int step = 2 * start.road + dir;
        const Road& road = roadOf(step);
        const Place at = dir ? turned(start) : start;
        const Line points = dir ? backwards(road.points) : road.points;
        const Spot facing = heading(points[static_cast<size_t>(at.piece)], points[static_cast<size_t>(at.piece) + 1]);
        const double first = coming && facing.x * coming->x + facing.y * coming->y < -0.3 ? kTurnRound : 0;
        if (start.road == end.road) {
            const Place goal = dir ? turned(end) : end;
            if (goal.along >= at.along) reach(steps + dir, first + price(step, goal.along - at.along), -1, 0);
        }
        reach(step, first + price(step, road.length - at.along), -1, apart(points.back(), b));
    }
    int found = -1;
    while (!heap.empty()) {
        const int n = take();
        if (done[static_cast<size_t>(n)]) continue;
        done[static_cast<size_t>(n)] = 1;
        if (n >= steps) {
            found = n;
            break;
        }
        const std::vector<int>& exits = g_net.exits[static_cast<size_t>(n & 1 ? roadOf(n).from : roadOf(n).to)];
        const Spot facing = arrives(n);
        for (const int next : exits) {
            const bool round = next == (n ^ 1);
            if (round && exits.size() > 1) continue;
            double turn = kTurnRound;
            if (!round) {
                const Spot to = leaves(next);
                const double ahead = facing.x * to.x + facing.y * to.y;
                turn = ahead < -0.5 ? kTurnSharp : (1 - ahead) * kTurn;
            }
            const double total = cost[static_cast<size_t>(n)] + turn;
            const Road& on = roadOf(next);
            if (next >> 1 == end.road) reach(steps + (next & 1), total + price(next, next & 1 ? on.length - end.along : end.along), n, 0);
            reach(next, total + price(next, on.length), n, apart(next & 1 ? on.points.front() : on.points.back(), b));
        }
    }
    if (found < 0) {  // two parts of the map no road joins
        way.joined = false;
        return way;
    }

    std::vector<int> taken{end.road * 2 + (found - steps)};
    for (int n = back[static_cast<size_t>(found)]; n >= 0; n = back[static_cast<size_t>(n)]) taken.push_back(n);
    std::reverse(taken.begin(), taken.end());
    way.line = {a};
    for (size_t i = 0; i < taken.size(); ++i) {
        const bool turn = taken[i] & 1;
        const Road& road = roadOf(taken[i]);
        const Line points = turn ? backwards(road.points) : road.points;
        Place first, last;
        first.at = points.front();
        last.at = points.back(), last.piece = static_cast<int>(points.size()) - 2;
        if (i == 0) first = turn ? turned(start) : start;
        if (i + 1 == taken.size()) last = turn ? turned(end) : end;
        Line part{first.at};
        for (int k = first.piece + 1; k <= last.piece; ++k) part.push_back(points[static_cast<size_t>(k)]);
        part.push_back(last.at);
        for (const Spot& p : part)
            if (apart(way.line.back(), p) > 0.01) way.line.push_back(p);
        addMiddles(part, way.middles);
    }
    if (apart(way.line.back(), b) > 0.01) way.line.push_back(b);
    else way.line.back() = b;
    if (way.line.size() == 1) way.line.push_back(b);
    return way;
}

// ---- Lines ------------------------------------------------------------------
// A smooth curve through every point (centripetal Catmull-Rom, which never loops
// back on itself).
inline Line curve(const Line& points, bool closed) {
    const int n = static_cast<int>(points.size());
    if (n < 3) {
        Line out = points;
        if (closed && n == 2) out.push_back(points[0]);
        return out;
    }
    const auto p = [&](int i) { return points[static_cast<size_t>(i)]; };
    const auto at = [&](int i) -> Spot {
        if (closed) return p((i + n) % n);
        if (i < 0) return {2 * p(0).x - p(1).x, 2 * p(0).y - p(1).y};
        if (i >= n) return {2 * p(n - 1).x - p(n - 2).x, 2 * p(n - 1).y - p(n - 2).y};
        return p(i);
    };
    const auto mix = [](Spot a, Spot b, double ta, double tb, double t) -> Spot {
        const double k = tb == ta ? 0 : (t - ta) / (tb - ta);
        return {a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k};
    };
    Line out{points[0]};
    for (int i = 0; i < (closed ? n : n - 1); ++i) {
        const Spot q[] = {at(i - 1), at(i), at(i + 1), at(i + 2)};
        double t[4] = {};
        for (int k = 1; k < 4; ++k) t[k] = t[k - 1] + std::max(1e-3, std::sqrt(std::hypot(q[k].x - q[k - 1].x, q[k].y - q[k - 1].y)));
        const int steps = std::max(2, static_cast<int>(std::ceil(metresBetween(q[1], q[2]) / 20)));
        for (int s = 1; s <= steps; ++s) {
            const double now = t[1] + ((t[2] - t[1]) * s) / steps;
            const Spot a0 = mix(q[0], q[1], t[0], t[1], now), a1 = mix(q[1], q[2], t[1], t[2], now), a2 = mix(q[2], q[3], t[2], t[3], now);
            out.push_back(s == steps ? q[2] : mix(mix(a0, a1, t[0], t[2], now), mix(a1, a2, t[1], t[3], now), t[1], t[2], now));
        }
    }
    return out;
}

// Points along `line` at even steps no longer than `step` metres, both ends kept.
inline Line evenly(const Line& line, double step) {
    const double total = lengthOf(line);
    if (line.size() < 2 || total == 0) return line.empty() ? Line{} : Line{line[0]};
    const size_t n = static_cast<size_t>(std::max(1.0, std::ceil(total / step)));
    Line out{line[0]};
    double passed = 0, next = total / static_cast<double>(n);
    for (size_t i = 1; i < line.size() && out.size() < n; ++i) {
        const double length = metresBetween(line[i - 1], line[i]);
        while (out.size() < n && passed + length >= next) {
            const double k = (next - passed) / length;
            out.push_back({line[i - 1].x + (line[i].x - line[i - 1].x) * k, line[i - 1].y + (line[i].y - line[i - 1].y) * k});
            next = total * static_cast<double>(out.size()) / static_cast<double>(n);
        }
        passed += length;
    }
    out.push_back(line.back());
    return out;
}

// ---- Routes -----------------------------------------------------------------
enum class Kind { Drive, Walk, Fly };

struct Shape {
    Kind kind = Kind::Drive;
    Line points;
    bool streets = false;    // keep to them; a drive always does
    bool roundTrip = false;  // finish back at the start
};

inline Line stopsOf(const Shape& s) {
    Line stops = s.points;
    if (s.roundTrip && !stops.empty()) stops.push_back(s.points[0]);
    return stops;
}

// Which way a line is going when it ends.
inline bool ending(const Line& line, Spot& out) {
    const Spot to = line.back();
    for (size_t i = line.size() - 1; i-- > 0;) {
        if (apart(to, line[i]) < 1) continue;
        out = heading(line[i], to);
        return true;
    }
    return false;
}

// By road through every stop: each leg carries on the way the last one was
// going, rather than turning round on the spot.
inline std::vector<Way> throughRoads(const Line& stops) {
    std::vector<Way> out;
    Spot coming;
    bool moving = false;
    for (size_t i = 1; i < stops.size(); ++i) {
        out.push_back(wayAlong(stops[i - 1], stops[i], moving ? &coming : nullptr));
        moving = ending(out.back().line, coming);
    }
    return out;
}

// A line with its corners rounded off, the way a drone takes them.
inline Line rounded(const Line& line) {
    Line out = evenly(line, 30);
    for (int pass = 0; pass < 6; ++pass) {
        const Line was = out;
        for (size_t i = 1; i + 1 < was.size(); ++i)
            out[i] = {(was[i - 1].x + 2 * was[i].x + was[i + 1].x) / 4, (was[i - 1].y + 2 * was[i].y + was[i + 1].y) / 4};
    }
    return out;
}

struct Route {
    std::vector<Line> legs;  // what's drawn: one line for each leg, or one for a flight
    Line path;               // what's saved: the places the game is sent to, in its own coordinates
    int cutOff = -1;         // the first point no road joins to the one before it
    double metres = 0;
};

inline Route plan(const Shape& s) {
    Route r;
    if (s.points.size() < 2) return r;
    const Line stops = stopsOf(s);
    std::vector<Way> ways;
    if (s.kind == Kind::Drive || s.streets) ways = throughRoads(stops);
    for (size_t i = 0; i < ways.size() && r.cutOff < 0; ++i)
        if (!ways[i].joined) r.cutOff = static_cast<int>((i + 1) % s.points.size());
    if (s.kind == Kind::Fly) {
        Line line;
        for (const Way& w : ways) line.insert(line.end(), w.line.begin(), w.line.end());
        r.legs = {s.streets ? rounded(line) : curve(s.points, s.roundTrip)};
        // Every stop of a flight is a visit when its heights are measured.
        r.path = evenly(r.legs[0], std::max(100.0, lengthOf(r.legs[0]) / 120));
        // One that closes goes straight on from its last stop to its first.
        if (s.roundTrip && r.path.size() > 3) r.path.pop_back();
    } else if (!ways.empty()) {
        for (const Way& w : ways) r.legs.push_back(w.line);
    } else {
        for (size_t i = 1; i < stops.size(); ++i) r.legs.push_back({stops[i - 1], stops[i]});
    }
    if (s.kind == Kind::Drive) {
        // Its stops, and between them the middle of each road it takes, so the
        // game's driver has only one way to go.
        constexpr double kApart = 90;
        r.path = {stops[0]};
        for (size_t i = 0; i < ways.size(); ++i) {
            for (const Spot& p : ways[i].middles)
                if (metresBetween(p, r.path.back()) >= kApart && metresBetween(p, stops[i + 1]) >= kApart) r.path.push_back(p);
            r.path.push_back(stops[i + 1]);
        }
    } else if (s.kind == Kind::Walk) {
        // Off the streets the game finds its own way: a place half way along a
        // straight line could be inside a building.
        for (size_t i = 0; i < r.legs.size(); ++i) {
            const Line leg = s.streets ? evenly(r.legs[i], 40) : r.legs[i];
            r.path.insert(r.path.end(), leg.begin() + (i == 0 || leg.empty() ? 0 : 1), leg.end());
        }
    }
    for (const Line& leg : r.legs) r.metres += lengthOf(leg);
    for (Spot& p : r.path) p = toGame(p);
    return r;
}

}  // namespace route
