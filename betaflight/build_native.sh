#!/bin/bash
# Builds Betaflight's simulator target (SITL) into .betaflight/ in the repo. With it, the sim flies
# the Air65 II with the real Betaflight. Without it, it uses its own small one.
# One time, a minute or so: it clones Betaflight (shallow, with the submodules that SITL needs),
# applies betaflight/patches/ and compiles. Needs make and a C compiler (Xcode's command line tools
# on a Mac).
#   betaflight/build_native.sh [BF_REF]      BF_REF is a tag (default: the pinned release)
set -e
cd "$(dirname "$0")/.."
ROOT=$PWD
REF=${1:-2026.12.2}
DIR=.betaflight
if [ ! -d "$DIR/.git" ]; then
  git clone --depth 1 --branch "$REF" https://github.com/betaflight/betaflight.git "$DIR"
fi
cd "$DIR"
if [ "$(git describe --tags --always)" != "$REF" ]; then
  echo "$DIR is not at $REF: remove it to build another version" >&2
  exit 1
fi
# One after the other: the makefile fetches them at the same time, and they trip over git's lock.
git submodule update --init --depth 1 src/config lib/modules/mavlink lib/modules/dronecan/libcanard
# The patches go onto the release's own source, again when one of them changes.
stamp=$(cat "$ROOT"/betaflight/patches/*.patch | git hash-object --stdin)
if [ "$(cat .git/sim001-patches 2>/dev/null)" != "$stamp" ]; then
  git checkout -q -- src
  git apply "$ROOT"/betaflight/patches/*.patch
  # A patch can change the compiler's flags, and make does not see that.
  make TARGET=SITL clean >/dev/null
  echo "$stamp" > .git/sim001-patches
fi
make TARGET=SITL -j"$(getconf _NPROCESSORS_ONLN)"
cp "obj/betaflight_${REF}_SITL" obj/betaflight_SITL
echo "built $DIR/obj/betaflight_SITL"
