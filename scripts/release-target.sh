#!/bin/bash
# Builds the programs of this repository for one kind of computer, and packs them in dist/NAME-VERSION-TARGET.tar.gz.
# The Release workflow starts one job with it for each line of scripts/release-targets.txt.
#
# Usage: scripts/release-target.sh VERSION TARGET
#
# The archive has the programs, the README and the license. When scripts/release-pack.sh exists, it gets the folder and
# the target, and can put more in. A Linux or Mac target is built with zig, so a Linux runner builds all of them; with musl
# a Linux program is static and runs on any distribution. This file belongs to rust-template; change it there (docs/templates.md).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1
target=$2

# The shims of rustup come first: a Rust from Homebrew would ignore rust-toolchain.toml and lack the targets.
cargo_bin=${CARGO_HOME:-$HOME/.cargo}/bin
[ ! -d "$cargo_bin" ] || export PATH="$cargo_bin:$PATH"
rustup toolchain install # the one in rust-toolchain.toml, when there is one
rustup show active-toolchain
rustc --version
installed=$(rustup target list --installed)
grep -qxF "$target" <<< "$installed" || rustup target add "$target"
build=(cargo build)
case $target in
  *-linux-* | *-apple-darwin)
    if ! command -v cargo-zigbuild > /dev/null; then
      zigbuild=${RUNNER_TEMP:-/tmp}/zigbuild # the release workflow caches it
      if [ ! -x "$zigbuild/bin/cargo-zigbuild" ] || ! "$zigbuild/bin/python3" -c 'import ziglang' 2> /dev/null; then
        python3 -m venv --clear "$zigbuild"
        "$zigbuild/bin/pip" install --quiet cargo-zigbuild==0.25.1 # brings zig with it
      fi
      export PATH="$zigbuild/bin:$PATH"
    fi
    build=(cargo zigbuild)
    if [[ $target == *-apple-darwin ]] && [ "$(uname -s)" != Darwin ]; then
      # The linker has to know which functions the frameworks of macOS have. Each line of this file names one:
      # FRAMEWORK FUNCTION. The program uses the real framework of the Mac that it runs on.
      frameworks="$PWD/target/frameworks"
      python3 scripts/apple-frameworks.py "$frameworks"
      export RUSTFLAGS="${RUSTFLAGS:-} -L framework=$frameworks"
    fi
    ;;
esac
"${build[@]}" --workspace --bins --release --locked --target "$target"

name="$(basename "$(git rev-parse --show-toplevel)")"
[ -z "${GH_REPO:-}" ] || name="${GH_REPO#*/}"
name="$name-$version-$target"
rm -rf "dist/$name"
mkdir -p "dist/$name"
cargo metadata --no-deps --format-version 1 |
  python3 -c 'import json, sys
for package in json.load(sys.stdin)["packages"]:
    for target in package["targets"]:
        if "bin" in target["kind"]:
            print(target["name"])' |
  while read -r program; do
    case $target in *-windows-*) program="$program.exe" ;; esac
    cp "target/$target/release/$program" "dist/$name/"
  done
for file in README.md LICENSE*; do [ ! -f "$file" ] || cp "$file" "dist/$name/"; done
[ ! -x scripts/release-pack.sh ] || scripts/release-pack.sh "dist/$name" "$target"
# Leaves out the metadata that macOS would add, which makes tar on Linux print warnings.
# Every file gets the time of the commit, and gzip writes none, so that the same build gives the same bytes.
python3 -c 'import os, sys
for folder, _, files in os.walk(sys.argv[1]):
    for path in [folder] + [os.path.join(folder, file) for file in files]:
        os.utime(path, (int(sys.argv[2]),) * 2)' "dist/$name" "$(git log -1 --format=%ct)"
COPYFILE_DISABLE=1 tar --no-xattrs -C dist -cf - "$name" | gzip -n > "dist/$name.tar.gz"
rm -rf "dist/$name"
