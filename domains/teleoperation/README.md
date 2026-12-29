# Teleoperation

The pilot's end of the link: the TX15 and its EdgeTX settings, and the ground control station that flies ArduPlane SITL and the sim over MAVLink.

| Path | What it holds |
| --- | --- |
| [console/](console/README.md) | `teleoperation_console` (binary `sim001_gcs`): the GPUI console with a PFD, a tactical map, mission planning and the sensor feed. |
| [command/](command/README.md) | `teleoperation_command` (binary `towers_app`): the commander app of Towers, a person's seat on the game server (`recreation_towers_server`). |
| [launcher/](launcher/README.md) | `teleoperation_launcher` (the root's own program, `sim001_launcher`: `cargo run --release` at the root): the GPUI window that sets up controllers and starts the sim, the station, a game of Towers or the manual build. |
| [core/](core) | `teleoperation_core`: the station without a screen (the MAVLink link, the vehicle's state, the map geometry, the debug log), shared by the console, the launcher and the iOS app |
| [ios/](ios) | `teleoperation_ios`: the station for iOS, a static library and C interface for the SwiftUI app in `ios/App` |
| [ios_driver/](ios_driver) | `teleoperation_ios_driver` (binary `sim001_ios_expect`): runs the expectation suite against the iOS station in the Simulator |
| [shared/](shared) | `teleoperation_shared`: what the sim and the console both use, the sensor feed wire protocol and the window layout planner. No dependencies |
| [edgetx/](edgetx) | The radio's SD card as files: `MODELS/` (one model for each aircraft), an empty `RADIO/` (the radio's own settings folder; the SD card has one) and `THEMES/` (SIM001 Night and SIM001 Day, generated from the shared theme by `cargo run -p illustration_theme --example edgetx`) |

## Installing on the radio

Plug the TX15 in as USB storage, then:

```bash
cargo run --release -p sim001_tasks -- tx15 "/Volumes/NO NAME"
```

[tools/tasks/src/tx15.rs](../../tools/tasks/src/tx15.rs) copies the widgets, the themes and the models, each to a `model<number>.yml`: EdgeTX lists no other names. A model that is on the card already keeps its sticks, switches, rates and trims, and gets the screens, the timer, the alerts and the sensors (the old file goes to `BACKUP/MODELS` on the card). The task says when its controls differ from ours, and `--replace "Air65 II"` puts all of our model there. `--as "Air65 II=My whoop"` is for a model with another name there.

The models also use widgets that come with EdgeTX's own SD card files: `BattAnalog`, and the built-in ones. Not in the repository, because they are someone else's (GPL): the [Betaflight scripts 1.8.0](https://github.com/betaflight/betaflight-tx-lua-scripts/releases/tag/1.8.0), whose folders `SCRIPTS` and `SOUNDS` go to the card (SHA-256 of the zip: `79406ddbfefe68971eaff2746c2e57c9347829bd406f8d43c313995a4c8370ac`). `RADIO/radio.yml` is not here either: it is one radio's calibration and number. The one setting that matters in it is Hardware, USB Serial (VCP): LUA.

The tests in `tx15.rs` check that the mode buttons are the `FLTMODE`s in `ardupilot/*.parm`, and that each aircraft has a model with `SIM001FC` on a view. If you save a model from the radio or Companion to here, empty its `modelRegistrationID`.

## Previewing in EdgeTX Companion

`edgetx/` has the same layout as the SD card, so Companion's simulator can use it directly:
open Companion, edit the radio profile (Settings, Radio Profiles) and set its **SD structure path**
to this folder, then press Simulate Radio (the toolbar's "Read from SD path" wants a `RADIO/radio.yml` and complains without one; the simulator doesn't). On the simulated radio, SYS then PAGE> to the Themes tab, long-press a theme and choose Set Active. Both themes show up under Radio
Settings, Themes, with no copying. The models need the names above: install to a copy of the folder with a `RADIO/radio.yml`. Regenerate the themes and restart the simulator to see a
change.

## The radio in serial mode

For the flight computer (see [aviation](../aviation/README.md)), the radio's USB serial port has
to be in the `LUA` mode and the `SIM001FC` widget (`WIDGETS/SIM001FC`) has to be on the model's main view. The widget is tracked here;
Companion's mirror of the SD card holds the rest, which is not.

`WIDGETS/FLTMODE` shows and speaks the flight mode of a Betaflight quadcopter (the Air65 II): from
its telemetry, from the sim's (through `SIM001FC`), or from the channels. Its tests: `lua test.lua`
in its folder.


## Debugging the autopilot

The station keeps what it knows of ArduPilot as a debug log, so that a plane that won't arm or a test that fails can be worked out from what passed between them.

- **The log** (`teleoperation_core::debug`): every command sent (with its parameters), every acknowledgement (a refusal is a warning), everything the autopilot said, the heartbeat lost and back, what changed in its state (mode, armed, GPS fix, EKF flags, a sensor going unhealthy), and the pings. Repeats are kept: the operator's MESSAGES list collapses them, this does not. The console writes it as it happens to `logs/debug/console.log`.
- **The ping:** a TIMESYNC every 2 s that ArduPilot echoes. The round trip and the loss are in the top bar (`PING 21 ms`) and the report.
- **The report:** link, heartbeat age, mode, armed, sensors that are present but not healthy (by name), whether the pre-arm checks pass and the last reason they didn't, EKF, GPS, last acknowledgement.
- **ArduPlane's own output** is kept in `arduplane.log` in its folder (`logs/sitl/`, `logs/sitl/opponent-N/`), after a line that says when each start was.
- **In the console:** the DEBUG button on the MESSAGES screen shows the report, the end of ArduPlane's output and the events, newest first. `SIM001_DEBUG_VIEW=1` opens on it.
- **In the launcher:** the log pane has a tab for each log file of a run (the console's debug log, ArduPlane's output), read as it grows.
- **When a console test fails** it prints the report, the last 80 events and the end of ArduPlane's output.
