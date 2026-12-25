#!/bin/bash
# Builds the package of the library as Cargo does it, in dist/. The Release workflow runs this: VERSION.
# --no-verify: the checks of the pull request compile the same code.
set -euo pipefail
cd "$(dirname "$0")/.."
rustup update stable --no-self-update > /dev/null
mkdir -p dist
cargo package --package hap --no-verify --allow-dirty --quiet
cp "target/package/hap-$1.crate" dist/
