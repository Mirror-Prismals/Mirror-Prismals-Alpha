#!/usr/bin/env bash
# Build the Rust worker used by the Mac VST2 audio bridge.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
  echo 'Build this worker on Apple Silicon macOS.' >&2
  exit 1
fi
manifest="$root/Platform/Vst2Compat/native_worker/Cargo.toml"
target="$root/target/vst2-native"
runtime="$root/build/vst2-compat"
cargo build --locked --release --manifest-path "$manifest" --target-dir "$target"
mkdir -p "$runtime"
staged="$(mktemp "$runtime/.mirror-vst2-worker-macos.XXXXXX")"
trap 'rm -f "$staged"' EXIT
install -m 0755 "$target/release/mirror-vst2-worker" "$staged"
mv -f "$staged" "$runtime/mirror-vst2-worker-macos"
echo "$runtime/mirror-vst2-worker-macos"
