"""Writes a ViceHook.dll that does nothing but count scripts, for twice_test.cpp."""
import re
import sys

definition, out = sys.argv[1:]
text = open(definition, encoding="utf-8").read().split("EXPORTS", 1)[1]
names = [n for n in re.findall(r"^\s*([A-Za-z_]\w*)", text, re.M) if n not in ("scriptRegister", "scriptUnregister")]
with open(out, "w", encoding="utf-8") as f:
    f.write("#define EXPORT __declspec(dllexport)\nstatic int scripts;\n")
    f.write("EXPORT void scriptRegister(void* module, void (*main)(void)) { ++scripts; }\n")
    f.write("EXPORT void scriptUnregister(void* module) { scripts = 0; }\n")
    f.write("EXPORT int stubScripts(void) { return scripts; }\n")
    f.writelines(f"EXPORT void* {n}(void) {{ return 0; }}\n" for n in names)
