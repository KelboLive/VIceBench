// What the command file and the in-game menu both do to the world. Kept in
// one place so a weather set from the menu is the weather a scene sets.
#pragma once

#include "landing.h"
#include "main.h"
#include "natives.h"

#include <algorithm>
#include <cmath>
#include <string>

namespace actions {

inline Hash hashOf(const std::string& name) { return MISC::GET_HASH_KEY(reinterpret_cast<Any>(name.c_str())); }

// SET_WEATHER_TYPE's flags are (now, persist, over time, seconds, clouds, -),
// as Kerosene read them from the game's own handler. Both of the first two
// have to be on: "now" alone is ignored for a weather outside the current
// cycle, which is every am_ one, and with all of them off, as this plugin
// used to pass, the call does nothing at all.
inline void setWeather(const std::string& name, bool frozen) {
    MISC::SET_WEATHER_TYPE(hashOf(name), TRUE, TRUE, FALSE, 0.0f, 2, FALSE);  // 2: the clouds change at once too
    MISC::_SET_WEATHER_TYPE_FROZEN(frozen ? TRUE : FALSE);
}

// The raise only ever raises, so clear first.
inline void setWanted(const Entity& player, int level) {
    PLAYER::CLEAR_PLAYER_WANTED_LEVEL(player);
    level = std::clamp(level, 0, 5);
    if (level > 0) PLAYER::VI_RAISE_PLAYER_WANTED_LEVEL(player, level);
}

// Unlike the two above, this one answers only to the player's index, not
// their ped (Kerosene's finding), whatever natives.h calls its argument.
inline int wanted() { return vh::invoke<int>(0xF6740262543ACD06ull, PLAYER::GET_PLAYER_INDEX()); }

inline bool g_invincible = false;  // as last asked for

inline void setInvincible(const Entity& player, bool on) {
    g_invincible = on;
    ENTITY::SET_ENTITY_INVINCIBLE(player, on ? TRUE : FALSE);
    ENTITY::SET_ENTITY_CAN_BE_DAMAGED(player, on ? FALSE : TRUE);
}

// Back to what was last asked for, after something else needed it on.
inline void restoreInvincible(const Entity& player) { setInvincible(player, g_invincible); }

// The model natives take 64-bit keys here, which natives.h's 32-bit Hash
// would cut in half.
constexpr uint64_t kRequestModel = 0x9DB903CF05D701C5ull, kModelLoaded = 0x622A2E49ED7C4747ull, kModelDone = 0xD742B065B5269106ull;

inline uint64_t modelOf(const Entity& e) { return vh::invoke<uint64_t>(0x6DEF2C9A2589560Cull, e); }  // GET_ENTITY_MODEL

// Waits for the model to load, so only on the command fiber.
inline bool loadModel(uint64_t model, std::string& why) {
    const auto loaded = [model] { return (vh::invoke<uint64_t>(kModelLoaded, model) & 0xFF) != 0; };
    for (int waited = 0; !loaded() && waited < 5000; waited += 50) {
        vh::invoke<void>(kRequestModel, model, FALSE);
        WAIT(50);
    }
    if (loaded()) return true;
    why = "the game didn't load that vehicle";
    return false;
}

inline bool makeVehicle(uint64_t model, const Vector3& at, float heading, Vehicle& made, std::string& why) {
    const bool ok = spawnVehicle(model, at, heading, &made) && made.valid();
    vh::invoke<void>(kModelDone, model);
    if (!ok) why = "the game didn't create that vehicle";
    return ok;
}

// The vehicle the player is at the wheel of, or none.
inline Entity driving(const Entity& player) {
    const Entity v = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
    return v.valid() && VEHICLE::GET_PED_IN_VEHICLE_SEAT(v, -1) == player ? v : Entity{};
}

// The car the last scene brought along, cleared away before the next one's.
inline Entity g_sceneCar;

inline void clearSceneCar(const Entity& keep) {
    if (g_sceneCar.valid() && !(g_sceneCar == keep) && ENTITY::DOES_ENTITY_EXIST(g_sceneCar)) {
        ENTITY::SET_ENTITY_AS_MISSION_ENTITY(g_sceneCar, TRUE, TRUE);
        Entity ref = g_sceneCar;  // takes the address of a reference and clears it
        VEHICLE::DELETE_VEHICLE(reinterpret_cast<Any>(&ref));
    }
    g_sceneCar = Entity{};
}

// Puts the player at the wheel of a `model` at an exact spot, as a recorded
// drive needs: its keys mean nothing on foot. The one they're in is used when
// it's the right model, mended, so runs in a row start from the same car.
inline bool seat(const Entity& player, uint64_t model, const Vector3& at, float heading, std::string& why) {
    Entity car = driving(player);
    if (!car.valid() || modelOf(car) != model) {
        if (!loadModel(model, why)) return false;
        const landing::Result there = landing::land(player, at, false, &heading, false);
        if (!there.ok) {
            why = there.message;
            return false;
        }
        clearSceneCar(Entity{});
        Vehicle made;
        if (!makeVehicle(model, at, heading, made, why)) return false;
        ENTITY::SET_ENTITY_VISIBLE(made, TRUE);
        PED::SET_PED_INTO_VEHICLE(player, made, -1);
        WAIT(100);
        car = g_sceneCar = made;
        if (!(driving(player) == car)) {
            why = "the game didn't put you in the vehicle";
            return false;
        }
    }
    const landing::Result landed = landing::land(car, at, false, &heading, false);
    if (!landed.ok) {
        why = landed.message;
        return false;
    }
    VEHICLE::SET_VEHICLE_FIXED(car);
    VEHICLE::SET_VEHICLE_ENGINE_ON(car, TRUE, TRUE, FALSE);
    VEHICLE::SET_VEHICLE_FORWARD_SPEED(car, 0.0f, FALSE);
    return true;
}

// The last vehicle put down from the menu. The game never clears away one that a
// script made, and a street full of them would end up in the benchmark: when the
// next one comes, this is the game's again, to remove once nobody's near.
inline Entity g_spawned;

inline void releaseSpawned() {
    if (g_spawned.valid() && !(g_spawned == g_sceneCar) && ENTITY::DOES_ENTITY_EXIST(g_spawned)) {
        Entity ref = g_spawned;
        ENTITY::SET_ENTITY_AS_NO_LONGER_NEEDED(reinterpret_cast<Any>(&ref));
    }
    g_spawned = Entity{};
}

// Puts a vehicle down in front of the player.
inline bool spawnAhead(const Entity& player, uint64_t model, std::string& why) {
    if (!loadModel(model, why)) return false;
    const Entity mine = PED::GET_VEHICLE_PED_IS_USING(player, FALSE);
    const Entity from = mine.valid() ? mine : player;
    Vector3 at = ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(from, Vector3{0.0f, mine.valid() ? 9.0f : 5.0f, 0.0f});
    const float standing = ENTITY::GET_ENTITY_COORDS(from, FALSE).z - 1.0f;
    float ground = 0.0f;
    // The probe answers the highest surface; one far from the player's feet
    // is a roof or a bridge.
    at.z = (landing::groundAt(at.x, at.y, &ground) && std::fabs(ground - standing) < 3.0f ? ground : standing) + 0.8f;
    Vehicle made;
    if (!makeVehicle(model, at, ENTITY::GET_ENTITY_HEADING(from), made, why)) return false;
    releaseSpawned();
    g_spawned = made;
    return true;
}

}  // namespace actions
