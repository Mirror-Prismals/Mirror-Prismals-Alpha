#!/bin/sh
# Fresh native capture through the real embedded workstation; no saved project edits.
set -eu
cd "$(dirname "$0")/.."
shot_camera=${1:-riverbank}
export WORMWOOD_PHOTO_CAMERA="$shot_camera"
export WORMWOOD_COMBINED_CAPTURE=1
export WORMWOOD_COMBINED_CAMERA_FRACTION="${WORMWOOD_COMBINED_CAMERA_FRACTION:-0.5}"
export WORMWOOD_WORKSTATION_BENCHMARK_SCENARIO=idle
export WORMWOOD_WORKSTATION_SIZE=1920x1080
export WORMWOOD_OUTPUT_ROOT="${WORMWOOD_OUTPUT_ROOT:-$PWD/output/photos/$shot_camera}"
mkdir -p "$WORMWOOD_OUTPUT_ROOT"
# Photo runs never inspect or alter the artist's personal library/preferences.
export WORMWOOD_USER_ROOT="$(mktemp -d /private/tmp/mirror-photo-user.XXXXXX)"
export WORMWOOD_SETTINGS_PATH="$WORMWOOD_USER_ROOT/settings.json"
exec target/release/wormwood --benchmark-game-workstation WebGPU --frames 8
