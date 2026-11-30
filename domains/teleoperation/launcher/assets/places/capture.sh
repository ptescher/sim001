#!/bin/sh
# The launcher's place pictures (480x270): each place from one view, with the 3D views'
# --capture. Run from the top of the repository after a release build of sim001_view and
# towers_view; Cypress and Berkeley need their map packs (maps/NAME/build).
set -e
out=$(mktemp -d)
view=target/release/sim001_view
export SIM001_SCALE=0.5 SIM001_SETTLE=4
$view --scene valley --capture "$out/valley" --at p=-350,90,-520,250,30,650,55
$view --scene village --capture "$out/village" --at p=280,140,330,650,5,760,55
$view --scene winter --capture "$out/winter" --at p=280,140,330,650,5,760,55
$view --map cypress --capture "$out/cypress" --at p=-400,120,0,150,0,0,55
$view --map berkeley --capture "$out/berkeley" --at p=0,120,-400,0,0,150,55
target/release/towers_view --capture "$out/towers" --at p=0,150,-700,0,0,100,55
for name in valley village winter cypress berkeley towers; do
  sips -s format jpeg -s formatOptions 82 -z 270 480 "$out/$name/p.png" \
    --out "domains/teleoperation/launcher/assets/places/$name.jpg" >/dev/null
done
