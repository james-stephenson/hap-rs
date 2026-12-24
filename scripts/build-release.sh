#!/bin/bash
# Builds the library and examples in release mode for Raspberry Pi 3 and 4, other Linux computers and Macs.
#
# Usage: scripts/build-release.sh [target ...]
# Needs zig and cargo-zigbuild (brew install zig cargo-zigbuild) and the targets (rustup target add <target>). The
# Linux programs are static, so they run on any distribution. They are left in target/<target>/release/examples, and
# the Mac ones in target/macos/<target>/release/examples.
set -euo pipefail
cd "$(dirname "$0")/.."

targets=("$@")
if [ ${#targets[@]} -eq 0 ]; then
    targets=(
        aarch64-unknown-linux-musl     # Raspberry Pi 3 and 4 with a 64-bit system, other arm64 computers
        armv7-unknown-linux-musleabihf # Raspberry Pi 3 and 4 with a 32-bit system
        x86_64-unknown-linux-musl      # Intel and AMD computers
    )
    if [ "$(uname -s)" = Darwin ]; then
        targets+=(aarch64-apple-darwin)
    fi
fi

linux=()
mac=()
for target in "${targets[@]}"; do
    case $target in
        *-apple-darwin) mac+=(--target "$target") ;;
        *) linux+=(--target "$target") ;;
    esac
done
build=(--release -p hap --lib --examples)
pids=()
if [ ${#mac[@]} -gt 0 ]; then
    # Cargo locks its build folder, so the Mac build has its own to run at the same time as the others.
    cargo build "${build[@]}" --target-dir "${CARGO_TARGET_DIR:-target}/macos" "${mac[@]}" 2>&1 | sed 's/^/[macos] /' &
    pids+=($!)
fi
if [ ${#linux[@]} -gt 0 ]; then
    # One command for all of them: Cargo builds them in parallel, and the build tools only once.
    cargo zigbuild "${build[@]}" "${linux[@]}" 2>&1 | sed 's/^/[linux] /' &
    pids+=($!)
fi
failed=0
for pid in "${pids[@]}"; do
    wait "$pid" || failed=1
done
[ $failed -eq 0 ] || { echo "A build failed." >&2; exit 1; }
echo "Built for: ${targets[*]}"
