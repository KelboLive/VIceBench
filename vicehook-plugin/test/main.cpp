#include <sys/wait.h>
#include <unistd.h>

#include "check.h"
#include "host.h"

// Each test gets its own process: the plugin keeps its state in globals, as
// it does in the game, and one test's must not reach the next.
int main() {
    int failed = 0;
    for (const Test& t : tests()) {
        fflush(stdout);
        const pid_t child = fork();
        if (child == 0) {
            host::reset();
            host::attach();
            t.body();
            fflush(stdout);
            _exit(g_failures ? 1 : 0);
        }
        int status = 0;
        waitpid(child, &status, 0);
        const bool ok = WIFEXITED(status) && WEXITSTATUS(status) == 0;
        failed += ok ? 0 : 1;
        printf("%s %s\n", ok ? "ok  " : "FAIL", t.name);
    }
    printf("%zu tests, %d failed\n", tests().size(), failed);
    return failed ? 1 : 0;
}
