# SIM001 Launcher

A [GPUI](https://gpui.rs) window, in the console's theme, that starts everything else:

```bash
cargo run --release        # at the root: the launcher is the root's own program, `sim001_launcher`
```

- **Four steps**, one screen each, with a large picture for each choice: *MODE* (FLY, GROUND STATION or TOWERS), *PLANE* (or *SEAT* for Towers), *PLACE* and *READY* (all that was picked, the options, the controllers and LAUNCH). NEXT and BACK go through them; the names along the top open one directly. The screens are `src/app/steps.rs`. Their pictures are in `pictures/`, taken with the 3D views by `pictures/capture.sh`.
- **Launch:** the simulator alone, or the whole ground station (sim, ArduPilot SITL and the console). *With ArduPilot* flies the T1-S VTOL (the station, or the sim, which starts its own ArduPilot). *Without* flies the plain T1-S Ranger in the sim, and in the station runs `--direct`: your sticks fly the plane through the sim's own modes while ArduPilot only reports. Pick the place, ray tracing, full screen or skipping the rebuild.
- **Towers:** *Towers* starts the commander app of [Towers](../command/README.md) on a game of your own (`towers_app --serve`): you command Blue, Red is the computer (or *Red: nobody* for a practice game), and *Drone cameras* turns the 3D view and the pictures from the drones on or off. It needs the AGENT build of ArduPlane. It is not in the app bundle yet, so the button is hidden there.
- **Real places:** when it starts, the launcher runs `mapbuild --if-changed` in the background for the places in `maps/`, into the user's data folder ([maps/README.md](../../../maps/README.md)). A picture says DOWNLOADING or NOT DOWNLOADED until its place can be flown. If LAUNCH needs a place that is not there yet, it stops the background download, runs `mapbuild` for that place alone with a progress bar in the log (read from its `[ 42%] …` lines), starts the program when the pack is there, and then the background goes on.
- **Controllers:** lists the USB joysticks and gamepads that are plugged in and what `controls.cfg` maps. *Set up controller* starts the sim with `--calibrate`, which opens the radio wizard (F2) as soon as it sees a controller, and the wizard saves `controls.cfg`.
- **Docs:** renders the manual from the specs and the last saved results (`expectation docs`), opens it, or re-runs the tests first (`cargo run --release -p sim001_tasks -- docs --no-sitl`).
- **Log:** the output of the one program running. Stop (or closing the launcher) ends it and everything it started. The SITL Docker container, if the station started one, is left to the station.

A radio with USB Serial (VCP) set to LUA shows up as a serial device, not a joystick. The launcher finds it (`/dev/cu.usbmodem…`, named by its USB product name) and lists it under Controllers. **TX15 on serial** (on by default when one is found) starts the station or the Towers cockpit with `--tx15-serial`, or the sim alone with `--flight-computer`, on that device, so the sticks, the telemetry and the console's MAVLink go through the radio.

## In an app bundle

`tools/bundle.sh` (from the repository root) builds `target/bundle/SIM001.app` (macOS; Linux and Windows get a folder with the launcher beside the programs). The launcher finds the bundle by a `sim001-bundle` marker in its resources, starts the bundled `sim001` and `sim001_gcs` directly instead of through cargo, and hands them `SIM001_HOME` (maps, docs, ArduPilot's files, the terrain map), `SIM001_BIN` and `SIM001_DATA`. `controls.cfg`, the flight logs and the maps that the launcher downloads live in the user's data folder, so the app can stay read-only. In a bundle there is nothing to build, so the docs buttons that render or re-run tests are hidden.
