#!/bin/sh
# The places' pictures (1280x720), for the launcher and the loading screen: each place from one
# view, with the 3D views' --capture. Run from the top of the repository after a release build of
# sim001_view and towers_view; Cypress and Berkeley need their map packs (mapbuild NAME).
# Name the places to take only those: capture.sh winter cypress
set -e
out=$(mktemp -d)
view=target/release/sim001_view
export SIM001_SCALE=1 SIM001_SETTLE=4
for name in ${*:-valley winter clubhouse cypress berkeley towers}; do
  to=domains/visualization/world/places/$name.jpg
  case $name in
    valley|winter) $view --scene "$name" --capture "$out/$name" --at p=280,140,330,650,5,760,55 ;;
    # The great room from its south-east corner: the fire, the tree and the open door.
    clubhouse) $view --scene clubhouse --capture "$out/$name" --at p=30.6,2.7,80.2,24.0,1.9,74.4,68 ;;
    cypress) $view --map cypress --capture "$out/$name" --at p=-400,120,0,150,0,0,55; to=maps/$name/preview.jpg ;;
    berkeley) $view --map berkeley --capture "$out/$name" --at p=0,120,-400,0,0,150,55; to=maps/$name/preview.jpg ;;
    towers) target/release/towers_view --capture "$out/$name" --at p=0,150,-700,0,0,100,55 ;;
    *) echo "$name: no such place" >&2; exit 2 ;;
  esac
  sips -s format jpeg -s formatOptions 82 -z 720 1280 "$out/$name/p.png" --out "$to" >/dev/null
done
