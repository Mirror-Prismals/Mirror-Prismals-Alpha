#!/usr/bin/env bash
# User-owned Linux SDKs only. Install the distro prerequisites in README first.
# This script neither launches Mirror nor changes the system audio service.
set -euo pipefail
if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
  printf 'This SDK setup currently supports x86-64 Linux.\n' >&2
  exit 1
fi
tools_root="$HOME/MirrorTools"
mkdir -p "$tools_root/downloads"
cd "$tools_root/downloads"
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v rustup >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -fL --retry 3 -o rustup-init \
    https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init
  curl --proto '=https' --tlsv1.2 -fL --retry 3 -o rustup-init.sha256 \
    https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init.sha256
  sha256sum -c rustup-init.sha256
  chmod +x rustup-init
  ./rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.92.0
fi
if ! rustup toolchain list | grep -q '^1\.92\.0-'; then
  rustup toolchain install 1.92.0 --profile minimal --no-self-update
fi

curl --proto '=https' --tlsv1.2 -fL --retry 3 -o wgpu-linux-x86_64-release.zip \
  https://github.com/gfx-rs/wgpu-native/releases/download/v27.0.4.0/wgpu-linux-x86_64-release.zip
printf '%s  %s\n' 271481ef76fbf3ea09631a6079e9493636ecf813cd9c92306c44a1a452991ba1 \
  wgpu-linux-x86_64-release.zip | sha256sum -c -
mkdir -p "$tools_root/wgpu-27.0.4.0"
unzip -oq wgpu-linux-x86_64-release.zip -d "$tools_root/wgpu-27.0.4.0"

curl --proto '=https' --tlsv1.2 -fL --retry 3 -o glfw-3.4.tar.gz \
  https://codeload.github.com/glfw/glfw/tar.gz/refs/tags/3.4
printf '%s  %s\n' c038d34200234d071fae9345bc455e4a8f2f544ab60150765d7704e08f3dac01 \
  glfw-3.4.tar.gz | sha256sum -c -
tar -xzf glfw-3.4.tar.gz -C "$tools_root"
cmake -S "$tools_root/glfw-3.4" -B "$tools_root/glfw-3.4-build" \
  -DGLFW_BUILD_WAYLAND=OFF -DGLFW_BUILD_X11=ON -DGLFW_BUILD_EXAMPLES=OFF \
  -DGLFW_BUILD_TESTS=OFF -DGLFW_BUILD_DOCS=OFF -DBUILD_SHARED_LIBS=ON \
  -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$tools_root/glfw-3.4-runtime"
cmake --build "$tools_root/glfw-3.4-build" --parallel 8
cmake --install "$tools_root/glfw-3.4-build"
printf '\nLinux SDKs ready. In the source directory, run:\nsource BuildSupport/Linux/environment.sh\n'
