#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
python3 BuildSupport/Parity/check.py --menu
if [ ! -d BuildSupport/browser/runtime/node_modules/@bjorn3/browser_wasi_shim ]; then
  npm ci --prefix BuildSupport/browser/runtime
fi
if [ ! -f output/browser-chuck/chuck.wasm ]; then
  python3 BuildSupport/browser/build_chuck.py
fi
RUSTFLAGS='-C link-arg=-zstack-size=16777216' cargo rustc --crate-type cdylib --target wasm32-wasip1 --lib --release --offline --locked
python3 BuildSupport/browser/package.py
