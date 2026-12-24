#pragma once
#include <cstdio>
#include <functional>
#include <string>
#include <vector>

struct Test {
    const char* name;
    std::function<void()> body;
};
inline std::vector<Test>& tests() {
    static std::vector<Test> all;
    return all;
}
inline int g_failures = 0;
#define TEST(name)                                                              \
    static void name();                                                         \
    static const bool name##_added = (tests().push_back({#name, name}), true);  \
    static void name()
#define CHECK(what)                                                             \
    do {                                                                        \
        if (!(what)) {                                                          \
            ++g_failures;                                                       \
            printf("  %s:%d: %s\n", __FILE__, __LINE__, #what);                 \
        }                                                                       \
    } while (0)
inline bool has(const std::string& text, const std::string& part) { return text.find(part) != std::string::npos; }
