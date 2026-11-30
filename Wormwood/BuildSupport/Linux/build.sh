#!/usr/bin/env bash
# Build the ordinary Linux engine; never start it or select a user project.
set -euo pipefail
cd "$(dirname "$0")/../.."
source BuildSupport/Linux/environment.sh
python3 BuildSupport/Parity/check.py --menu
cargo build --release --offline --locked
exec python3 BuildSupport/Linux/package_release.py
