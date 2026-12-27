// The built ViceBenchNatives.asi, loaded twice into one program, as when ViceHook
// runs a copy and the layer loads the installed one. Only the first may do
// anything, and once that's gone the next one can. ViceHook.dll is a stand-in,
// made from the SDK's list of what it exports:
//
//   python make_vicehook.py <ViceHook.def> vicehook_stub.c
//   cl /LD vicehook_stub.c /Fe:ViceHook.dll
//   cl /std:c++17 /EHsc twice_test.cpp
//   twice_test.exe ..\..\ViceBenchNatives.asi
#include <windows.h>

#include <cstdio>
#include <string>

namespace {
int g_failures = 0;
#define CHECK(what) \
    do { \
        if (!(what)) { \
            ++g_failures; \
            printf("FAIL line %d: %s\n", __LINE__, #what); \
        } \
    } while (0)
}  // namespace

int main(int argc, char** argv) {
    if (argc < 2) return 2;
    const HMODULE vicehook = LoadLibraryA("ViceHook.dll");
    CHECK(vicehook != nullptr);
    if (!vicehook) return 1;
    const auto scripts = reinterpret_cast<int (*)()>(reinterpret_cast<void*>(GetProcAddress(vicehook, "stubScripts")));
    CHECK(scripts != nullptr);
    if (!scripts) return 1;

    CHECK(CopyFileA(argv[1], "first.asi", FALSE) && CopyFileA(argv[1], "second.asi", FALSE));
    const HMODULE first = LoadLibraryA("first.asi");
    CHECK(first != nullptr);
    CHECK(scripts() == 2);
    const HMODULE second = LoadLibraryA("second.asi");
    CHECK(second != nullptr && second != first);
    CHECK(scripts() == 2);
    // The extra one takes nothing with it.
    FreeLibrary(second);
    CHECK(scripts() == 2);
    // ViceHook reloads its plugins: the old one goes, then the new one comes.
    FreeLibrary(first);
    CHECK(scripts() == 0);
    CHECK(LoadLibraryA("second.asi") != nullptr);
    CHECK(scripts() == 2);

    printf(g_failures ? "%d failed\n" : "twice ok\n", g_failures);
    return g_failures ? 1 : 0;
}
