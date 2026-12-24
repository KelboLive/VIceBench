// ViceBench Control: a small Kerosene addon that does two things, both
// things only Kerosene's addon API can do (not the separate, standalone
// vicehook-plugin, which has no way to turn a vehicle name into a model
// key and no visibility into Kerosene's own menu at all):
//
//  1. Writes the player's live position/heading to position.json, so
//     vicebench (a separate process, which never reads or writes the
//     game's own memory) can check the game is actually where a benchmark
//     scene expects before a run starts, instead of only trusting a manual
//     "yes, I'm in position" click.
//  2. Watches for KEROSENE_EVENT_ENTITY_SPAWNED (ABI 1.1) and remembers the
//     64-bit model key of the last vehicle Kerosene spawned -- i.e. whatever
//     you just picked with Kerosene's own Vehicle Spawner -- in
//     last_spawn.json, so vicebench's "Capture vehicle" button can read
//     back exactly what you chose. On a later run, vicebench can ask this
//     addon to spawn that same model key again at the scene's recorded
//     starting position via a small file-based command, the same pattern
//     the standalone vicehook-plugin uses for its own commands.
//
// Built only against Kerosene's existing, documented, public addon API
// (ABI 1.2, include/kerosene_addon.h) -- no teleport or weather control
// here, and nothing beyond what any other addon can already do. See
// docs/kerosene-integration-proposal.md in the vicebench repo for the
// proposed follow-up (an additive ABI 1.3 with teleport_to/set_weather),
// which this addon does not depend on and will keep working without.
//
// Build with build.bat, then copy ViceBenchControl.asi next to
// Kerosene.asi in the game's mods folder.
#include "kerosene_addon.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <windows.h>

namespace {
const KeroseneApiV1* g_api = nullptr;
bool g_enabled = true;
double g_sinceWrite = 0;
char g_dataDir[512] = "";
int g_writeCount = 0;
bool g_lastOk = false;

// 0: no vehicle spawn seen yet this session. Set from onEntitySpawned,
// which only fires for something Kerosene itself spawned -- using its own
// Vehicle Spawner is exactly that, so this is "whatever you last picked
// there", nothing more.
uint64_t g_lastVehicleModelKey = 0;

// 4 Hz is plenty for "is the game in position yet" / "is there a spawn
// command waiting" and easy on disk -- this isn't meant to drive anything
// frame-by-frame.
constexpr double kWriteIntervalSeconds = 0.25;

struct SpawnJob {
    uint64_t modelKey;
    float x, y, z, heading;
    char resultPath[600];
};

void writePositionFile() {
    if (g_dataDir[0] == '\0') return;

    float at[4] = {0, 0, 0, 0};
    const bool ok = g_api->get_player_position(g_api->context, at) == KEROSENE_OK;
    g_lastOk = ok;

    char tmpPath[600], finalPath[600];
    snprintf(tmpPath, sizeof tmpPath, "%sposition.json.tmp", g_dataDir);
    snprintf(finalPath, sizeof finalPath, "%sposition.json", g_dataDir);

    FILE* f = fopen(tmpPath, "wb");
    if (!f) return;
    if (ok) {
        fprintf(f, "{\"valid\":true,\"x\":%.3f,\"y\":%.3f,\"z\":%.3f,\"heading\":%.5f,\"write_count\":%d}\n",
                at[0], at[1], at[2], at[3], g_writeCount);
    } else {
        // No player ped yet -- a loading screen, or between sessions.
        fprintf(f, "{\"valid\":false,\"write_count\":%d}\n", g_writeCount);
    }
    fclose(f);

    // Replace, not just write: vicebench polls this file from another
    // process, and should never be able to read a half-written one.
    MoveFileExA(tmpPath, finalPath, MOVEFILE_REPLACE_EXISTING);
    ++g_writeCount;
}

void writeLastSpawnFile() {
    if (g_dataDir[0] == '\0') return;
    char tmpPath[620], finalPath[620];
    snprintf(tmpPath, sizeof tmpPath, "%slast_spawn.json.tmp", g_dataDir);
    snprintf(finalPath, sizeof finalPath, "%slast_spawn.json", g_dataDir);
    FILE* f = fopen(tmpPath, "wb");
    if (!f) return;
    fprintf(f, "{\"vehicle_model_key\":%llu}\n", static_cast<unsigned long long>(g_lastVehicleModelKey));
    fclose(f);
    MoveFileExA(tmpPath, finalPath, MOVEFILE_REPLACE_EXISTING);
}

void onEntitySpawned(void*, const KeroEventV1* event) {
    if (!event || !event->data || event->data_size < sizeof(KeroEntitySpawnedV1)) return;
    const auto* spawned = static_cast<const KeroEntitySpawnedV1*>(event->data);
    if (spawned->kind != KEROSENE_ENTITY_VEHICLE) return;
    g_lastVehicleModelKey = spawned->model;
    writeLastSpawnFile();
}

// Reads up to `capacity - 1` bytes (leaving room for the NUL) and returns true
// when the file was opened and read. Sets `overflow` when the file is larger
// than the buffer, so the content was truncated mid-way -- for the command JSON
// that would parse as garbage (a half-field or a wrong number) rather than fail,
// so the caller must treat an overflow as "command too large" instead of
// silently misparsing. The current writer emits a tiny fixed-shape command, far
// under the cap; this is belt-and-braces so a future larger command can't be
// silently corrupted. Returns false only when the file can't be opened (no
// command waiting).
bool readFileToBuffer(const char* path, char* out, size_t capacity, bool& overflow) {
    FILE* f = fopen(path, "rb");
    if (!f) return false;
    const size_t n = fread(out, 1, capacity - 1, f);
    overflow = fgetc(f) != EOF;  // one more byte exists?
    fclose(f);
    out[n] = '\0';
    return true;
}

// A tiny, deliberately narrow field reader for this addon's own flat command
// format -- not a general JSON parser, same approach the standalone
// vicehook-plugin uses for its own command file. Both readers locate `"key":`
// then parse the value. A missing key, a missing colon, or a value that isn't a
// number (strtoull/strtod consume nothing and return 0) all report false -- so
// garbage in the command file fails the required-field check and writes a clear
// error result, instead of silently parsing as 0 and spawning a vehicle at the
// origin with model key 0.
bool readUintField(const char* json, const char* key, unsigned long long& out) {
    char needle[64];
    snprintf(needle, sizeof needle, "\"%s\"", key);
    const char* k = strstr(json, needle);
    if (!k) return false;
    const char* colon = strchr(k, ':');
    if (!colon) return false;
    char* end = nullptr;
    const unsigned long long v = strtoull(colon + 1, &end, 10);
    if (end == colon + 1) return false;  // nothing consumed -- not a number
    out = v;
    return true;
}

bool readFloatField(const char* json, const char* key, float& out) {
    char needle[64];
    snprintf(needle, sizeof needle, "\"%s\"", key);
    const char* k = strstr(json, needle);
    if (!k) return false;
    const char* colon = strchr(k, ':');
    if (!colon) return false;
    char* end = nullptr;
    const double v = strtod(colon + 1, &end);
    if (end == colon + 1) return false;  // nothing consumed -- not a number
    out = static_cast<float>(v);
    return true;
}

// Writes `message` into a JSON string slot, escaping the two characters that
// would break it (`"` and `\`) plus the control chars JSON forbids raw. The
// current messages are fixed strings with none of these, but the result file is
// read by vicebench's JSON parser, so an unescaped quote or backslash in a
// future message would corrupt it -- escape at the source so it can't happen.
void writeJsonEscaped(FILE* f, const char* s) {
    for (const unsigned char* p = reinterpret_cast<const unsigned char*>(s); *p; ++p) {
        const unsigned char c = *p;
        switch (c) {
            case '"': fputs("\\\"", f); break;
            case '\\': fputs("\\\\", f); break;
            case '\n': fputs("\\n", f); break;
            case '\r': fputs("\\r", f); break;
            case '\t': fputs("\\t", f); break;
            default:
                if (c < 0x20) fprintf(f, "\\u%04x", c);  // other control chars
                else fputc(c, f);
        }
    }
}

void writeSpawnResult(const char* resultPath, bool ok, const char* message) {
    char tmpPath[620];
    snprintf(tmpPath, sizeof tmpPath, "%s.tmp", resultPath);
    FILE* f = fopen(tmpPath, "wb");
    if (!f) return;
    if (ok) {
        fprintf(f, "{\"ok\":true}\n");
    } else {
        fputs("{\"ok\":false,\"message\":\"", f);
        writeJsonEscaped(f, message);
        fputs("\"}\n", f);
    }
    fclose(f);
    // Atomic replace (same pattern as the position/last-spawn writes): a
    // remove()+rename() pair leaves a window where the result file is briefly
    // absent, so a vicebench poll could miss it; MoveFileEx with REPLACE is a
    // single atomic swap with no such gap.
    MoveFileExA(tmpPath, resultPath, MOVEFILE_REPLACE_EXISTING);
}

// Fire-and-forget acknowledgment: written the moment a spawn command file
// is consumed, before the job is even queued. No result is ever expected
// back -- vicebench just checks this file exists on a timeout, so an ack
// means "loaded and saw the command, then got stuck" rather than "never
// loaded at all". Same atomic tmp+replace pattern as the results.
void writeAckFile() {
    if (g_dataDir[0] == '\0') return;
    char tmpPath[620], finalPath[620];
    snprintf(tmpPath, sizeof tmpPath, "%svicebench-ack.json.tmp", g_dataDir);
    snprintf(finalPath, sizeof finalPath, "%svicebench-ack.json", g_dataDir);
    FILE* f = fopen(tmpPath, "wb");
    if (!f) return;
    fprintf(f, "{\"consumed_at\":%lld}\n", static_cast<long long>(time(nullptr)));
    fclose(f);
    // Atomic replace, matching the position/last-spawn/result writes (a
    // remove()+rename() pair would leave a brief absent-file window).
    MoveFileExA(tmpPath, finalPath, MOVEFILE_REPLACE_EXISTING);
}

// Runs on Kerosene's worker fiber via post_job -- spawn_vehicle requires
// this (KEROSENE_NOT_IN_JOB otherwise) because creating an entity waits
// frames for it to actually exist.
void onSpawnJob(void* user) {
    SpawnJob* job = static_cast<SpawnJob*>(user);
    // Shutdown clears g_api while this job may still be queued on the worker
    // fiber, and Kerosene still invokes onSpawnJob for a successfully-posted
    // job -- so guard the null API instead of dereferencing it (a crash on
    // shutdown). writeSpawnResult only touches the file, not g_api, so it is
    // safe here; report the failure and free the job either way so a job that
    // runs after shutdown can't leak or crash.
    if (g_api == nullptr) {
        writeSpawnResult(job->resultPath, false, "addon shut down before the spawn ran");
        delete job;
        return;
    }
    uint64_t handle[2] = {0, 0};
    const int32_t rc = g_api->spawn_vehicle(g_api->context, job->modelKey, job->x, job->y, job->z, job->heading, handle);
    if (rc == KEROSENE_OK) {
        writeSpawnResult(job->resultPath, true, "");
    } else {
        char msg[64];
        snprintf(msg, sizeof msg, "spawn_vehicle failed (code %d)", rc);
        writeSpawnResult(job->resultPath, false, msg);
    }
    delete job;
}

// vicebench owns the file format; this addon only ever touches its
// command/result/ack files in its own data folder plus the addon-API calls
// above -- nothing else on disk, no game files, no other process.
void pollForSpawnCommand() {
    if (g_dataDir[0] == '\0' || !KEROSENE_API_HAS(g_api, spawn_vehicle) || !KEROSENE_API_HAS(g_api, post_job)) return;
    char commandPath[620];
    snprintf(commandPath, sizeof commandPath, "%svicebench-command.json", g_dataDir);
    char buf[2048];
    bool overflow = false;
    if (!readFileToBuffer(commandPath, buf, sizeof buf, overflow)) return;  // no command waiting
    remove(commandPath);  // consume it immediately so a stuck job can't be re-run on the next poll
    writeAckFile();       // consumed -- stamp it before anything else, so a stuck job still has an ack

    char resultPath[620];
    snprintf(resultPath, sizeof resultPath, "%svicebench-result.json", g_dataDir);

    // An over-length command was truncated mid-JSON; parsing it would yield a
    // half-field or a wrong number. Consume it (done above) and report it as too
    // large rather than misparsing, so vicebench gets a definite result, not a
    // timeout against a command that can never be honored.
    if (overflow) {
        writeSpawnResult(resultPath, false, "spawn command file too large");
        return;
    }

    unsigned long long modelKey = 0;
    float x = 0, y = 0, z = 0, heading = 0;
    if (!readUintField(buf, "model_key", modelKey) || !readFloatField(buf, "x", x) || !readFloatField(buf, "y", y) ||
        !readFloatField(buf, "z", z)) {
        writeSpawnResult(resultPath, false, "spawn_vehicle command needs model_key, x, y, z");
        return;
    }
    readFloatField(buf, "heading", heading);  // optional, defaults to 0

    auto* job = new SpawnJob{};
    job->modelKey = modelKey;
    job->x = x;
    job->y = y;
    job->z = z;
    job->heading = heading;
    snprintf(job->resultPath, sizeof job->resultPath, "%s", resultPath);
    // post_job only *schedules* the job -- onSpawnJob (which owns and frees
    // `job`) runs later, on the worker fiber, only if this returns OK. A
    // non-OK return (KEROSENE_QUEUE_FULL and the like) means onSpawnJob
    // never runs, so without this check `job` would leak on every such
    // failure and vicebench would just sit waiting for a result file that
    // was never going to come, until its own timeout gave up.
    const int32_t rc = g_api->post_job(g_api->context, "vicebench-spawn-vehicle", onSpawnJob, job);
    if (rc != KEROSENE_OK) {
        delete job;
        char msg[64];
        snprintf(msg, sizeof msg, "couldn't queue the spawn (code %d)", rc);
        writeSpawnResult(resultPath, false, msg);
    }
}

void onTick(void*, double dt) {
    g_sinceWrite += dt;
    if (g_sinceWrite < kWriteIntervalSeconds) return;
    g_sinceWrite = 0;
    // The toggle is labeled "Write position file" and gates ONLY that write.
    // Spawn-command polling must run regardless of it: vicebench's checkpoint
    // auto-spawn (and the "Capture vehicle" round-trip) posts a spawn command
    // and waits for the result/ack file, so gating the poll on the position
    // toggle would silently kill all spawning when the toggle is off -- the
    // command file would sit unconsumed until vicebench's timeout misdirected
    // the error. Poll first (always), then write the position file only when
    // enabled.
    pollForSpawnCommand();
    if (g_enabled) writePositionFile();
}

void onEnabled(void*, int32_t v) { g_enabled = v != 0; }

void onStatusText(void*, char* out, uint32_t capacity) {
    // The toggle gates only the position write; spawn-command polling runs
    // regardless, so "Off" here means "not writing position.json", not "the
    // addon is inert" -- say so, so a user doesn't read it as spawning being
    // dead (vicebench's checkpoint auto-spawn still works while it's off).
    if (!g_enabled) snprintf(out, capacity, "Position writes off (spawning still active)");
    else if (g_writeCount == 0) snprintf(out, capacity, "Waiting for first write...");
    else if (g_lastOk) snprintf(out, capacity, "OK (%d writes)", g_writeCount);
    else snprintf(out, capacity, "No player ped yet (%d writes)", g_writeCount);
}

void onFolderText(void*, char* out, uint32_t capacity) { snprintf(out, capacity, "%s", g_dataDir); }
}  // namespace

extern "C" {
KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_info(KeroseneAddonInfoV1* out) {
    out->abi_major = KEROSENE_ADDON_ABI_MAJOR;
    out->abi_minor = 2;
    snprintf(out->id, sizeof out->id, "io.github.vicebench.control");
    snprintf(out->name, sizeof out->name, "VIceBench Control");
    snprintf(out->version, sizeof out->version, "0.2");
    return KEROSENE_OK;
}

KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_init(const KeroseneApiV1* api) {
    if (api->abi_major != KEROSENE_ADDON_ABI_MAJOR) return KEROSENE_UNSUPPORTED_ABI;

    // This addon only does one thing, and that thing needs both of
    // these -- on an older Kerosene missing either, load harmlessly
    // with nothing wired up rather than half-working.
    if (!KEROSENE_API_HAS(api, get_player_position) || !KEROSENE_API_HAS(api, get_data_dir)) {
        return KEROSENE_OK;
    }

    g_api = api;
    void* c = api->context;

    if (api->get_data_dir(c, g_dataDir, sizeof g_dataDir) != KEROSENE_OK) {
        g_dataDir[0] = '\0';
    }

    const KeroMenu page = api->menu_create(c, "VIceBench Control");
    const KeroItem enabled = api->add_toggle(
        c, page, "Write position file",
        "Writes your live position/heading to a file vicebench can check before starting a benchmark run. "
        "Turning this off only stops the position write; vehicle spawning (including vicebench's "
        "checkpoint auto-spawn) keeps working.",
        g_enabled ? 1 : 0, onEnabled, nullptr);
    if (KEROSENE_API_HAS(api, item_set_saved)) api->item_set_saved(c, enabled, 1);
    api->add_info(c, page, "Status", "", onStatusText, nullptr);
    api->add_info(c, page, "Data folder", "Where position.json/last_spawn.json are written.", onFolderText, nullptr);

    api->register_tick(c, onTick, nullptr);

    if (KEROSENE_API_HAS(api, subscribe)) {
        api->subscribe(c, KEROSENE_EVENT_ENTITY_SPAWNED, onEntitySpawned, nullptr);
    }
    return KEROSENE_OK;
}

KEROSENE_EXPORT void KEROSENE_CALL kerosene_addon_shutdown(void) { g_api = nullptr; }
}
