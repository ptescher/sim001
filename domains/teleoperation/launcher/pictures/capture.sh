#!/bin/sh
# The pictures of the launcher's choices (1280x720), but for the places': each plane held still in
# front of the camera (sim001_view --plane), and the valley of Towers (towers_view). Run from the top
# of the repository after a release build of both; the picture over Berkeley needs its map pack.
# The TOWERS card has the place's own picture (visualization/world/places/capture.sh). station.jpg is the console in docs/gcs_guided.png. The launcher shows the middle of a picture and
# shades its lower half for the text, so the subject is above the centre.
# Name the pictures to take only those: capture.sh vtol air65
set -e
out=$(mktemp -d)
to=domains/teleoperation/launcher/pictures
export SIM001_SCALE=1 SIM001_SETTLE=4
# plane NAME PLACE PLANE VIEW
plane() { target/release/sim001_view $2 --plane "$3" --capture "$out" --at "$1=$4"; }
towers() { target/release/towers_view --capture "$out" --at "$1=$2"; }
for name in ${*:-fly station vtol cruza seeker3 ranger air65 freestyle commander pilot spectator}; do
  case $name in
    fly) plane fly "--scene valley" 281.285,139.753,331.493,124,28,0 280,140,330,650,40,760,45 ;;
    vtol) plane vtol "--scene valley" 280.931,139.868,331.082,284,-14,0 280,140,330,650,40,760,40 ;;
    seeker3) plane seeker3 "--scene valley" 280.258,139.964,330.300,289,-10,0,quad 280,140,330,650,60,760,40 ;;
    ranger) plane ranger "--scene valley" 281.326,140.227,329.423,281,14,0,ranger 280,140,330,900,190,60,40 ;;
    air65) plane air65 "--scene valley" 280.130,139.946,330.153,285,-8,0,whoop 280,140,330,560,10,660,40 ;;
    freestyle) plane freestyle "--map berkeley" 0.000,119.930,-399.590,145,50,0,quad 0,120,-400,0,0,150,45 ;;
    cruza) plane cruza "--scene valley" 278.966,139.984,331.007,81,6,90 280,140,330,-100,90,700,40 ;;
    commander) towers commander 0,650,1,0,0,0,60 ;;
    pilot) towers pilot 0,9,330,20,8,0,75 ;;
    spectator) towers spectator 420,260,520,0,0,-40,50 ;;
    station) sips -c 900 1600 --cropOffset 100 339 docs/gcs_guided.png --out "$out/station.png" >/dev/null ;;
    *) echo "$name: no such picture" >&2; exit 2 ;;
  esac
  sips -s format jpeg -s formatOptions 82 -z 720 1280 "$out/$name.png" --out "$to/$name.jpg" >/dev/null
done
