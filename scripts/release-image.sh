#!/bin/bash
# Prepares the container image of a release from the programs that are built already, so nothing is compiled again.
# The Release workflow runs this when there is a Containerfile, after the archives are in dist/.
#
# Usage: scripts/release-image.sh VERSION FOLDER
#
# FOLDER gets the content of each archive in linux/amd64, linux/arm64 or linux/arm/v7, which is what TARGETPLATFORM says
# in a Containerfile. The platforms are printed for the build. Only static programs (musl) fit in the small base image.
# This file belongs to rust-template; change it there (docs/templates.md).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1
folder=$2
platforms=()
while read -r target; do
  case $target in
    x86_64-unknown-linux-musl) platform=linux/amd64 ;;
    aarch64-unknown-linux-musl) platform=linux/arm64 ;;
    armv7-unknown-linux-musleabihf) platform=linux/arm/v7 ;;
    *) continue ;; # not for a container
  esac
  mkdir -p "$folder/$platform"
  tar -xzf dist/*-"$version-$target".tar.gz --strip-components=1 -C "$folder/$platform"
  platforms+=("$platform")
done < <(python3 .github/release.py targets | python3 -c 'import json, sys; print(*json.load(sys.stdin), sep="\n")')
[ ${#platforms[@]} -gt 0 ] || { echo "scripts/release-targets.txt has no target for a container" >&2; exit 1; }
(IFS=,; echo "${platforms[*]}")
