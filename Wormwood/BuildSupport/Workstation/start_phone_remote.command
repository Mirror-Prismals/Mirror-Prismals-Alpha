#!/bin/zsh
# Start the workspace DAW with its opt-in local-network transport remote.
set -eu
cd "${0:A:h}/../.."
ulimit -s 65520
export WORMWOOD_REMOTE=1
cargo run --offline --locked -- --daw-only WebGPU
