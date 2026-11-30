#!/bin/zsh
# Build the direct game, optional instance launcher, installer, and separate mod packages.
# Opening a product or installing a package is always a user action.
set -eu
cd -- "${0:A:h}"
python3 BuildSupport/Parity/check.py --menu
exec python3 BuildSupport/macOS/build_app.py
