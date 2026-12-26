#!/bin/bash
# Bundles the launcher, the sim, the viewer, the tag runner, the expectation tool, the map builder, the ground station,
# the Towers commander app with its game server and 3D view, ArduPlane SITL, the maps and the docs into one app. Build it
# on the OS you want it for.
#   tools/bundle.sh [--no-build] [--no-docs]
#     macOS    target/bundle/SIM001.app, and SIM001-macos.zip beside it
#     Linux    target/bundle/sim001-linux/ (run sim001_launcher), and sim001-linux.tar.gz
#     Windows  (Git Bash) target/bundle/sim001-windows/ and sim001-windows.zip; untested
# In the bundle the programs sit beside the launcher, and the rest (maps, docs, ArduPilot's files,
# the console's terrain map) in the resources: Contents/Resources of the .app, or the folder itself.
# The launcher tells the programs where, with SIM001_HOME, SIM001_BIN and SIM001_DATA (controls.cfg
# and flight logs go to the user's data folder, since the app itself is read-only).
# ArduPlane SITL is bundled if ardupilot/build_native.sh has built it, and both the sim and the
# station then run without Docker (the station starts one ArduPlane per plane, yours and the
# computer pilots'). Without it they fall back to Docker. Towers needs its AGENT mode with the plan
# executor (AGENT_EXEC=1): the AGENT build is bundled if there is one (AP_BUNDLE, else
# .ardupilot-agent, else .ardupilot, which the release builds with AGENT_EXEC=1); it flies the sim
# and the station too.
set -e
cd "$(dirname "$0")/.."
ROOT=$PWD
build=1; docs=1
for a in "$@"; do case $a in --no-build) build=0;; --no-docs) docs=0;; esac; done

case "$(uname -s)" in
  Darwin) os=macos; exe="";;
  Linux) os=linux; exe="";;
  MINGW*|MSYS*|CYGWIN*) os=windows; exe=".exe";;
  *) echo "unsupported OS" >&2; exit 1;;
esac

if [ $build = 1 ]; then
  echo "== building the sim, the viewer, the tag runner, the expectation tool, the map builder, the console, Towers and the launcher"
  cargo build --release -p sim001 -p visualization_viewer -p cognition_runner -p expectation -p visualization_mapbuild -p teleoperation_console \
    -p teleoperation_command -p recreation_towers_server -p recreation_towers_view
fi
SIM=target/release/sim001$exe
GCS=target/release/sim001_gcs$exe
LAUNCHER=target/release/sim001_launcher$exe
# The other programs: the viewer of a real plane, the tag runner, the expectation tool, the map builder.
EXTRA="target/release/sim001_view$exe target/release/cognition_runner$exe target/release/expectation$exe target/release/mapbuild$exe"
# Towers: the commander app, its game server and the 3D view with the drones' cameras.
EXTRA="$EXTRA target/release/towers_app$exe target/release/towers_server$exe target/release/towers_view$exe"
for f in "$SIM" "$GCS" "$LAUNCHER" $EXTRA; do [ -x "$f" ] || { echo "missing $f (build first)" >&2; exit 1; }; done

if [ $docs = 1 ]; then
  echo "== rendering the docs from the saved test results"
  cargo run -q --release -p expectation -- docs expectations docs || echo "(docs not re-rendered: using docs/ as it is)"
fi

OUT=target/bundle
rm -rf "$OUT" 2>/dev/null || { sleep 2; rm -rf "$OUT"; }; mkdir -p "$OUT"
case $os in
  macos) APP="$OUT/SIM001.app"; BIN="$APP/Contents/MacOS"; RES="$APP/Contents/Resources";;
  *) APP="$OUT/sim001-$os"; BIN="$APP"; RES="$APP";;
esac
mkdir -p "$BIN" "$RES"

cp "$LAUNCHER" "$BIN/"; cp "$SIM" "$BIN/"; cp "$GCS" "$BIN/"
for f in $EXTRA; do cp "$f" "$BIN/"; done
AP=""
for d in ${AP_BUNDLE:-} .ardupilot-agent .ardupilot; do
  if [ -x "$d/build/sitl/bin/arduplane$exe" ]; then AP=$d; break; fi
done
if [ -n "$AP" ]; then
  echo "== ArduPlane SITL from $AP"
  strings "$AP/build/sitl/bin/arduplane$exe" | grep -q "Agent: executor" || echo "note: $AP has no AGENT mode: Towers won't fly"
  cp "$AP/build/sitl/bin/arduplane$exe" "$BIN/"
  mkdir -p "$RES/.ardupilot/Tools/autotest/models"
  cp "$AP/Tools/autotest/models/plane.parm" "$RES/.ardupilot/Tools/autotest/models/"
else
  echo "note: no native ArduPlane (ardupilot/build_native.sh): the bundle will need Docker for ArduPilot"
fi

if [ -x .betaflight/obj/betaflight_SITL ]; then
  echo "== Betaflight SITL from .betaflight"
  cp .betaflight/obj/betaflight_SITL "$BIN/"
else
  echo "note: no Betaflight (betaflight/build_native.sh): the whoop will fly on the sim's own small one"
fi
mkdir -p "$RES/betaflight"; cp -R betaflight/. "$RES/betaflight/"

echo "== resources: maps, ArduPilot's files, docs, terrain map"
mkdir -p "$RES/maps"
for m in maps/*/; do
  n=$(basename "$m")
  mkdir -p "$RES/maps/$n"
  cp "$m"map.txt "$m"preview.jpg "$RES/maps/$n/" 2>/dev/null || true
  # The built pack, without the download cache.
  [ -d "$m/build" ] && rsync -a --exclude cache "$m/build" "$RES/maps/$n/"
done
cp maps/README.md "$RES/maps/" 2>/dev/null || true
mkdir -p "$RES/ardupilot"; find ardupilot -maxdepth 1 -type f -exec cp {} "$RES/ardupilot/" \;
rsync -a --exclude results docs/ "$RES/docs/"
mkdir -p "$RES/assets"
# The real places' maps (mapbuild); the Alpine Valley's is exported below.
[ ! -d domains/teleoperation/console/assets ] || rsync -a --exclude '/terrain_*' domains/teleoperation/console/assets/ "$RES/assets/"
# The maps drawn from the 3D world: the station's Alpine Valley, and the three places of Towers. They are
# exported afresh, straight into the bundle: the checkout keeps the ones it has when the terrain
# changes, and the installed app must not write into itself.
echo "== exporting the maps"
T="$ROOT/$RES/domains/teleoperation/command/assets"
mkdir -p "$T/alpine" "$T/alpine-winter"
pids=""
"$SIM" --export-map "$ROOT/$RES/assets" & pids="$pids $!"
VIEW=target/release/towers_view$exe
"$VIEW" --export-map "$T" & pids="$pids $!"
"$VIEW" --export-map "$T/alpine" --place alpine & pids="$pids $!"
"$VIEW" --export-map "$T/alpine-winter" --place alpine-winter & pids="$pids $!"
for p in $pids; do wait "$p"; done
for d in "$RES/assets" "$T" "$T/alpine" "$T/alpine-winter"; do
  for f in terrain_map.png terrain_map.txt terrain_height.bin; do
    [ -s "$d/$f" ] || { echo "the map export left no $d/$f" >&2; exit 1; }
  done
done
cp controls.cfg.example "$RES/"
cp README.md "$RES/"
echo "SIM001 ${SIM001_VERSION:-$(git describe --always --dirty 2>/dev/null || echo dev)}" > "$RES/sim001-bundle"

case $os in
  macos)
    cp domains/teleoperation/launcher/icon/sim001.icns "$RES/SIM001.icns"
    cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>SIM001</string>
	<key>CFBundleDisplayName</key><string>SIM001</string>
	<key>CFBundleIdentifier</key><string>dev.t1s.sim.launcher</string>
	<key>CFBundleExecutable</key><string>sim001_launcher</string>
	<key>CFBundleIconFile</key><string>SIM001</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleVersion</key><string>1</string>
	<key>CFBundleShortVersionString</key><string>0.1.0</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.games</string>
	<key>LSSupportsGameMode</key><true/>
	<key>GCSupportsGameMode</key><true/>
	<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
    # SIM001_VERSION (the release workflow sets it from the tag) replaces the version in the plist.
    [ -z "$SIM001_VERSION" ] || sed -i '' "s#<string>0.1.0</string>#<string>$SIM001_VERSION</string>#" "$APP/Contents/Info.plist"
    # Ad-hoc signed, so that macOS treats the copy as a normal app (right-click, Open the first time
    # if it came from the internet). A Developer ID signature and notarization are up to you.
    codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || echo "(codesign failed: the app is unsigned)"
    (cd "$OUT" && ditto -c -k --keepParent SIM001.app SIM001-macos.zip)
    echo "$APP  ($(du -sh "$APP" | cut -f1)), $OUT/SIM001-macos.zip";;
  linux)
    (cd "$OUT" && tar czf sim001-linux.tar.gz sim001-linux)
    echo "$APP  ($(du -sh "$APP" | cut -f1)), $OUT/sim001-linux.tar.gz";;
  windows)
    (cd "$OUT" && powershell -NoProfile -Command "Compress-Archive -Path sim001-windows -DestinationPath sim001-windows.zip")
    echo "$APP  ($(du -sh "$APP" | cut -f1)), $OUT/sim001-windows.zip";;
esac
