#!/usr/bin/env bash
# Source this file before a native Linux build. SDKs stay outside the source tree.
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  printf 'Source this script: source BuildSupport/Linux/environment.sh\n' >&2
  exit 2
fi
export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.92.0
export WORMWOOD_NATIVE_PREFIX=/usr
export WORMWOOD_LINUX_WGPU_ROOT="${WORMWOOD_LINUX_WGPU_ROOT:-$HOME/MirrorTools/wgpu-27.0.4.0}"
export WORMWOOD_WEBGPU_INCLUDE="$WORMWOOD_LINUX_WGPU_ROOT/include/webgpu"
export WORMWOOD_WEBGPU_LIBRARY="$WORMWOOD_LINUX_WGPU_ROOT/lib/libwgpu_native.so"
export WORMWOOD_GLFW_LIBRARY="${WORMWOOD_GLFW_LIBRARY:-$HOME/MirrorTools/glfw-3.4-runtime/lib/libglfw.so.3}"
export WORMWOOD_VULKAN_LIBRARY=libvulkan.so.1
if [[ -z "${WORMWOOD_JACK_LIBRARY:-}" ]]; then
  export WORMWOOD_JACK_LIBRARY=libjack.so.0
  # Use the running desktop audio service when its JACK provider is available.
  # An explicit user override remains authoritative; no server is started here.
  if [[ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/pipewire-0" ]]; then
    for mirror_jack in /usr/lib/x86_64-linux-gnu/pipewire-0.3/jack/libjack.so.0 \
      "$HOME/MirrorTools/pipewire-jack/root/usr/lib/x86_64-linux-gnu/pipewire-0.3/jack/libjack.so.0"; do
      if [[ -f "$mirror_jack" ]]; then
        export WORMWOOD_JACK_LIBRARY="$mirror_jack"
        break
      fi
    done
    unset mirror_jack
  fi
fi
export WORMWOOD_JACK_SERVER="${WORMWOOD_JACK_SERVER:-default}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/MirrorBuild/target}"
for mirror_required in "$WORMWOOD_WEBGPU_INCLUDE/wgpu.h" "$WORMWOOD_WEBGPU_LIBRARY" "$WORMWOOD_GLFW_LIBRARY"; do
  if [[ ! -f "$mirror_required" ]]; then
    printf 'Missing Linux graphics dependency: %s\n' "$mirror_required" >&2
    unset mirror_required
    return 1
  fi
done
unset mirror_required
