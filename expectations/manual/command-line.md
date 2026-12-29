# Command-line options

Use this page when you start the programs from a terminal. The launcher ([[The launcher]]) sets these for you.

## The sim (`cargo run --release --bin sim001 -- …`)

| Option | What it does |
| --- | --- |
| `--aircraft t1s-vtol` | The T1-S VTOL with its own ArduPilot. This is the default. |
| `--aircraft t1s-ranger` | The plain T1-S Ranger, with no flight controller |
| `--aircraft seeker3` | The DeepSpace Seeker 3 quadcopter, with its own ArduPilot |
| `--aircraft air65` | The BETAFPV Air65 II whoop, with the flight modes of Betaflight and no ArduPilot |
| `--aircraft seeker3-betaflight` | The DeepSpace Seeker 3 on Betaflight, with a 4S 850 mAh battery and no ArduPilot |
| `--raytrace` | Ray-traced shadows, global illumination and reflections |
| `--map NAME` | A real place: `cypress` or `berkeley` |
| `--scene NAME` | The Alpine Valley in summer (`valley`, the default) or in winter (`winter`). With `clubhouse`, it is winter and a small quadcopter on Betaflight starts indoors. |
| `--fullscreen` | Start in borderless full screen |
| `--ardupilot` | Use the sim as the physics of an ArduPlane SITL that you start yourself |
| `--direct` | With ArduPilot: your sticks fly the plane through the sim's own modes |
| `--flight-computer PORT` | Read the radio on a serial port, and send telemetry back to it. The sim ignores the USB controller. |
| `--feed [PORT]`, `--feed-size WxH` | Stream the sensor camera over TCP (default port 5600) |
| `--window-rect x,y,w,h`, `--title-bar N` | Place the window |
| `--exit-with-parent` | Quit when the program that started the sim quits |
| `--mute` | Start with the sound off. O turns it on. |
| `--calibrate` | Open the radio wizard at the start |
| `--debug-input` | Print every stick and button change |
| `--selftest` | Print the flight-model numbers, with no window |

## The station (`cd domains/teleoperation/console && cargo run --release -- …`)

| Option | What it does |
| --- | --- |
| `--station` | Start everything: the sim, ArduPilot SITL, the sensor feed and the console |
| `--map NAME` | A real place |
| `--direct` | Start in Direct control |
| `--raytrace` | Run the sim with ray tracing |
| `--layout single` | Tile all windows on the main display |
| `--no-build` | Do not build the sim first |
| `--no-radio` | Connect to ArduPilot directly, with no radio stand-in |
| `--flight-computer` | Use the simulated TX15 on the serial line |
| `--sensor` | Open the sensor feed alone |
| `--connect ADDR` | Without `--station`: connect the console to an aircraft at this address. See [[Connecting to a real aircraft]]. |
| `--origin LAT,LON,ALT` | The point that the map measures from: your launch point |
| `--aircraft ID` | With `--station`: the plane to fly, `t1s-vtol` or `seeker3` |

## Environment

| Variable | What it does |
| --- | --- |
| `SIM001_MISSION_FILE` | The file that SAVE and LOAD of the console use. The default is `mission.wpl` in the folder that the station started in. |
| `SIM001_TREE_FRAC` | The share of the forest to draw, for example `0.5` |
| `SIM001_HOME`, `SIM001_BIN`, `SIM001_DATA` | Where the maps, the programs and your settings are. The app bundle sets them. |
| `SIM001_MAPS` | A folder for the downloaded real places, in place of the usual one. See [[Downloading the map of a real place]]. |

## Files

| File | What it holds |
| --- | --- |
| `controls.cfg` | Your radio and gamepad mapping. See [[Controls]]. |
| `ardupilot/t1s.parm` | The ArduPilot parameters of the T1-S |
| `logs/sitl/` | The flight logs of ArduPilot (`.BIN`) |
