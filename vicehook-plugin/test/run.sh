#!/usr/bin/env bash
# Runs the plugin's logic against a stand-in for the game (host.cpp). Needs
# only g++ and the ViceHook SDK headers:
#     VICEHOOK_SDK=/path/to/kerosene/sdk/vicehook vicehook-plugin/test/run.sh
set -euo pipefail
cd "$(dirname "$0")"
: "${VICEHOOK_SDK:?set it to the ViceHook SDK folder}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
g++ -std=c++20 -O1 -g -w -Ishim -I"$VICEHOOK_SDK/inc" -DNATIVES_H="\"$VICEHOOK_SDK/inc/natives.h\"" \
    ./*.cpp ../vice_bench_natives.cpp -o "$out/plugin-test"
"$out/plugin-test"
