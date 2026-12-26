// Both plugins' files in the folders people really have: another alphabet, a
// path past Windows' 260 letters. On Windows itself, where that goes wrong.
// It also loads the built ViceBenchControl.asi the way Kerosene does and lets
// it answer a command from such a folder.
//
//   cl /std:c++17 /EHsc /utf-8 /I<Kerosene>\include folders_test.cpp
//   folders_test.exe ..\..\..\kerosene-addon\ViceBenchControl.asi
#include "../../files.h"
#include "kerosene_addon.h"

#include <cstdint>
#include <cstdlib>
#include <cstring>

namespace {
int g_failures = 0;
#define CHECK(what) \
    do { \
        if (!(what)) { \
            ++g_failures; \
            printf("FAIL line %d: %s\n", __LINE__, #what); \
        } \
    } while (0)

std::string tempFolder() {
    wchar_t temp[MAX_PATH + 1];
    GetTempPathW(MAX_PATH + 1, temp);
    char out[MAX_PATH * 3];
    WideCharToMultiByte(CP_UTF8, 0, temp, -1, out, sizeof out, nullptr, nullptr);
    return std::string(out) + "vicebench-" + std::to_string(GetCurrentProcessId()) + "\\";
}

bool makeFolder(const std::string& path) {
    const std::string name = path.substr(0, path.size() - 1);
    return CreateDirectoryW(files::wide(name).c_str(), nullptr) || GetLastError() == ERROR_ALREADY_EXISTS;
}

void testFolder(const std::string& folder) {
    const std::string file = folder + "request.txt";
    std::string text;
    CHECK(!files::read(file, text));
    CHECK(files::write(file, "one"));
    CHECK(files::write(file, "two\nlines"));
    CHECK(files::read(file, text) && text == "two\nlines");
    CHECK(!files::read(file + ".tmp", text));
    CHECK(files::remove(file));
    CHECK(!files::read(file, text));
}

std::string g_data;
KeroTickFn g_tick = nullptr;
KeroJobFn g_job = nullptr;
void* g_jobUser = nullptr;

void testControl(const char* built, const std::string& mods) {
    g_data = mods + "io.github.vicebench.control\\";
    CHECK(makeFolder(g_data));
    const std::string plugin = mods + "ViceBenchControl.asi";
    CHECK(CopyFileW(files::wide(built).c_str(), files::wide(plugin).c_str(), FALSE));
    HMODULE module = LoadLibraryW(files::wide(plugin).c_str());
    CHECK(module != nullptr);
    if (!module) return;
    CHECK(files::folderOf(module) == mods);

    KeroseneApiV1 api = {};
    api.size = sizeof api;
    api.abi_major = KEROSENE_ADDON_ABI_MAJOR;
    api.get_data_dir = [](void*, char* out, uint32_t capacity) -> int32_t {
        if (g_data.size() >= capacity) return KEROSENE_LIMIT;
        memcpy(out, g_data.c_str(), g_data.size() + 1);
        return KEROSENE_OK;
    };
    api.get_player_position = [](void*, float at[4]) -> int32_t {
        at[0] = 1, at[1] = 2, at[2] = 3, at[3] = 0;
        return KEROSENE_OK;
    };
    api.menu_create = [](void*, const char*) -> KeroMenu { return 1; };
    api.add_toggle = [](void*, KeroMenu, const char*, const char*, int32_t, KeroToggleFn, void*) -> KeroItem { return 1; };
    api.add_info = [](void*, KeroMenu, const char*, const char*, KeroTextFn, void*) -> KeroItem { return 1; };
    api.item_set_saved = [](void*, KeroItem, int32_t) -> int32_t { return KEROSENE_OK; };
    api.subscribe = [](void*, uint32_t, KeroEventFn, void*) -> int32_t { return 1; };
    api.register_tick = [](void*, KeroTickFn fn, void*) -> int32_t {
        g_tick = fn;
        return KEROSENE_OK;
    };
    api.post_job = [](void*, const char*, KeroJobFn fn, void* user) -> int32_t {
        g_job = fn;
        g_jobUser = user;
        return KEROSENE_OK;
    };
    api.spawn_vehicle = [](void*, uint64_t key, float x, float, float, float, uint64_t*) -> int32_t {
        return key == 18446744073709551615ull && x == -12.5f ? KEROSENE_OK : KEROSENE_ERROR;
    };
    const auto init = reinterpret_cast<int32_t(KEROSENE_CALL*)(const KeroseneApiV1*)>(
        reinterpret_cast<void*>(GetProcAddress(module, "kerosene_addon_init")));
    CHECK(init != nullptr);
    if (!init) return;
    CHECK(init(&api) == KEROSENE_OK);
    CHECK(files::write(g_data + "vicebench-command.json",
                       "{\"model_key\":18446744073709551615,\"x\":-12.5,\"y\":0,\"z\":4}"));
    CHECK(g_tick != nullptr);
    if (g_tick) g_tick(nullptr, 1.0);
    std::string text;
    CHECK(files::read(g_data + "position.json", text) && text.find("\"x\":1.000") != std::string::npos);
    CHECK(files::read(g_data + "vicebench-ack.json", text));
    CHECK(!files::read(g_data + "vicebench-command.json", text));
    CHECK(g_job != nullptr);
    if (g_job) g_job(g_jobUser);
    CHECK(files::read(g_data + "vicebench-result.json", text) && text == "{\"ok\":true}\n");
}
}  // namespace

int main(int argc, char** argv) {
    const std::string temp = tempFolder();
    CHECK(makeFolder(temp));
    testFolder(temp);
    // No Windows language has all of these letters.
    const std::string other = temp + "Игры Ελλάδα 東京 łódź 🌴\\";
    CHECK(makeFolder(other));
    testFolder(other);
    std::string deep = other;
    for (int i = 0; i < 6; ++i) {
        deep += "папка с очень длинным названием, как бывает у людей " + std::to_string(i) + "\\";
        CHECK(makeFolder(deep));
    }
    CHECK(files::wide(deep).size() > 300);
    testFolder(deep);
    if (argc > 1) testControl(argv[1], other);
    printf(g_failures ? "%d failed\n" : "folders ok\n", g_failures);
    return g_failures ? 1 : 0;
}
