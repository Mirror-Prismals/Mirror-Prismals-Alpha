#!/bin/sh
# Probe the actual game crate, never a replacement editor/demo crate.
set -eu
cd "$(dirname "$0")/../.."
exec cargo check --target wasm32-wasip1 --offline --locked "$@"
