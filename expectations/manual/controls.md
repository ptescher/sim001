# Controls

This page lists every way to fly SIM001: the keyboard, a Nintendo Switch Pro Controller, and a RadioMaster TX15 (or another EdgeTX radio). It also lists the keys of the commander app of Towers. For the radio, it also shows how to set it up. Press H in the sim at any time to see the keys on screen.

## Keyboard

| Key | Action |
| --- | --- |
| W / S, A / D (or the arrow keys) | Pitch (S is nose up), and roll |
| Q / E | Rudder (the V-tail mix, with differential thrust) |
| Shift / Ctrl | Throttle up and down |
| 1 to 5, 0 | Throttle at 20, 40, 60, 80 or 100 %, and cut |
| Space | Throw the plane |
| R | Pick the plane up again |
| V | Fit a fresh battery |
| M | Flight mode: MANUAL, ANGLE (self-levelling), ACRO (rate). On the Air65 II and the Seeker 3 on Betaflight, without a radio: ANGLE, HORIZON, ACRO |
| L | Low and high rates |
| X | Differential thrust on and off |
| C | Camera: line of sight, chase, FPV |
| Z | Auto-zoom in the line-of-sight view |
| O | Sound on and off |
| [ and ], comma and full stop, / | Wind speed, wind direction, turbulence |
| F5 / F6 | Render resolution down and up |
| P | Pause |
| H or F1 | Help |
| F2 | Radio calibration |
| F3 | Raw controller axes |
| F4 | Radio and gamepad profile |
| F8 | The readings of the sim in the FPV view, on and off (only with the real Betaflight) |
| F11 | Full screen |
| G / T | Start a pylon race or a game of tag. The same key stops it. |
| K | [[Trick lessons]], then the games CALL-OUTS and FREESTYLE, then off |
| I | Show and hide the [[game places]], the balloons that start the games |
| B / N | With a flight controller: the arm switch, and the next mode. On the Air65 II and the Seeker 3 on Betaflight, without a radio, B arms and disarms. |
| F | Turtle mode of the Air65 II and the Seeker 3 on Betaflight, without a radio |
| J | Station: change between ArduPilot and Direct control |
| Esc | Close help, the controller overlay or the calibration wizard |
| Cmd+Q | Quit |

To throw the plane, hold the throttle above 55 %, or press Space.

## Nintendo Switch Pro Controller

On macOS the sim reads the controller directly over USB or Bluetooth. It uses Mode 2: the left stick is rudder and throttle, and the right stick is roll and pitch. Set `gamepad.stick_mode = 1` in `controls.cfg` for Mode 1. Press HOME to show a diagram of what each button does.

| Button | Action |
| --- | --- |
| B (bottom) | Launch |
| A (right) | Camera |
| X (top) | Flight mode |
| Y (left) | Rates |
| + | Reset |
| − (minus) | Pause |
| ZL / ZR | Throttle cut, throttle up |
| L / R | ArduPilot arm, ArduPilot mode |
| HOME | Controller layout overlay |
| D-pad up | Auto-zoom in the line-of-sight view |
| D-pad right | Turtle mode of a quadcopter on Betaflight |

## RadioMaster TX15

Do these three steps once. The sim saves the result in `controls.cfg`.

1. **Load the models.** Plug the radio in as USB storage. Run `cargo run --release -p sim001_tasks -- tx15 "/Volumes/NO NAME"`, with the folder of its SD card. This puts a model for each aircraft on the card, with its screens, and the widgets and themes (see *The models on the radio* below). Eject the card, and choose the model *T1S VTOL* in the radio. Channels 1 to 4 are the sticks. CH5 is SE, the arm switch. CH8 is the mode channel: the six buttons on the front give QHOVER, QLOITER, FBWA, CRUISE, AUTO and QRTL. CH11 and CH12 are the knobs P1 and P2. Then plug the radio in over USB, and choose *USB Joystick (HID)* when EdgeTX asks.
2. **Calibrate the sticks.** Start the sim. Press F2. Put the sticks in the centre with the throttle all the way down, and press Enter. Move each stick when the wizard asks. Press Enter to skip the buttons.
3. **Map the switches.** Copy `controls.cfg.example` to `controls.cfg`. Press F3, move SE, press a mode button and turn each knob. Put the name of the axis that changes on the matching line: `radio.arm`, `radio.mode`, `radio.zoom` and `radio.view`.

P1 zooms the line-of-sight camera. P2 picks the view. Throttle is absolute, as on the real radio. Rates and expo come from the sim.

For the screen and the colours of the radio, there are two EdgeTX themes, SIM001 Night and SIM001 Day, in `domains/teleoperation/edgetx/THEMES`. Copy the folders to the `THEMES` folder of the SD card, and choose one under Radio Settings, Themes.

### The radio on its serial line, with telemetry

A USB joystick only sends the sticks. On its serial line, the TX15 sends the sticks and also gets telemetry from the sim: the mode, armed or not, the battery and the attitude. It works with every aircraft in the sim, with the ground station, and in the cockpit of Towers.

The *SIM001FC* widget does the work on the radio. A radio without it on the model sends nothing.

1. Plug the radio in as USB storage. Copy the folder `domains/teleoperation/edgetx/WIDGETS/SIM001FC` to the `WIDGETS` folder of its SD card.
2. On the radio, set *USB Serial (VCP)* to *LUA* in the hardware settings.
3. Do this for each model that you fly: open *Screen setup*, and choose *SIM001FC* for a zone of a main view.
4. Plug the radio in, and choose the serial port (*VCP*) when EdgeTX asks.
5. In the launcher, click READY at the top of the window. *TX15 ON SERIAL* is on. Click LAUNCH.

The second line of the HUD says *Radio on its serial line* when the sticks arrive. If the radio sends no sticks, the HUD says so, and the keyboard flies until it does. When the radio has sent its sticks and then stops, the autopilot sees a lost radio, as in the air.

Before you fly, move the right stick forward. The dot in the right box on the HUD must go up.

### The Air65 II with the radio

The whoop ([[Flying a whoop]]) has the switches of the real Air65 II. Use the model that you fly the real one with, not *T1S VTOL*: that model has other switches on these channels. The right stick sets the lean, and the left stick sets the throttle and the yaw.

| Channel | Switch | What it does |
| --- | --- | --- |
| CH5 (AUX1) | SA | Arms the whoop from 1700 to 2100 µs. The throttle must be closed. |
| CH6 (AUX2) | SB | ANGLE from 900 to 1300 µs, HORIZON from 1300 to 1700 µs, and ACRO above 1700 µs |
| CH7 (AUX3) | SC | Turtle mode from 1700 to 2100 µs, when you arm the whoop: see [[Turning the whoop over after a crash]] |
| CH8 (AUX4) | SD | The beeper from 1700 to 2100 µs: the HUD shows BEEPER |

#### Limit the throttle with S1

The whoop has much more power than it needs indoors. In our *Air65 II* model, the knob S1 limits the throttle, for the sim and for the real whoop:

| S1 | Full throttle gives | The whoop hovers at approximately |
| --- | --- | --- |
| All the way down | 50 % | 80 % of the stick |
| In the centre | 75 % | 53 % of the stick |
| All the way up | 100 % | 40 % of the stick |

Set S1 before you arm. It also works in flight, and then the power changes as you turn it. The closed throttle is always 0 %, so the whoop arms at each position of S1. Do not also set a throttle limit in Betaflight: the two limits multiply.

#### Turtle mode on the real whoop

In turtle mode the motors stop by themselves when the whoop is over. The simulated Betaflight has `crashflip_rate = 30` for this. Betaflight has 0 if you do not change it: the motors then push for as long as the stick is out, and the whoop can go on round to its back. To get the same on your real whoop, enter `set crashflip_rate = 30` and `save` in the CLI of Betaflight Configurator.

The sim does what CH6 says. If the radio locks CH6 low, the whoop stays in ANGLE. The top line of the HUD shows the mode, and ARMED or DISARMED. Move each switch once before you fly, and look at that line. If it is wrong, press F3, move the switch, and put the axis that changes on the line `radio.ch5`, `radio.ch6`, `radio.ch7` or `radio.ch8` of `controls.cfg`.

The sim starts in the view from the pilot box. Press C twice for the FPV view. If you gave P2 to the view, you can turn it all the way up instead. P2 changes the view only when you turn it.

#### The mode on the radio's screen

The FLTMODE widget shows the flight mode in large letters on the TX15, and says it when it changes.

1. Plug the radio in as USB storage. Copy the folder `domains/teleoperation/edgetx/WIDGETS/FLTMODE` to the `WIDGETS` folder of its SD card.
2. On the radio, open *Screen setup* of the model. Choose *FLTMODE* for a zone of the main view.

The word in the corner says where the mode is from:

| Word | The mode is |
|---|---|
| DRONE | What the real whoop reports by telemetry |
| SIM | What the sim reports on the serial line |
| SWITCHES | What the radio sends on CH6. In USB joystick mode the sim cannot report to the radio. |

#### Check the sticks

Before you fly, lean the right stick forward with the whoop on the ground. The dot in the right box on the HUD must go up. If it goes down, do step 2 again.

### The Air65 II and Betaflight

The sim can fly the Air65 II with the real Betaflight (2026.12.2), as a program on your computer. Then the arming rules, the modes, the PID loop and the rates are Betaflight's own. The motors, the battery and the air are the sim's.

1. In the folder of the repository, run `betaflight/build_native.sh` once. It takes about a minute.
2. Start the launcher and choose the Air65 II. The READY step says *Betaflight built*. Click LAUNCH.

The top line of the HUD ends with *Betaflight*. If the whoop does not arm, the middle of the screen gives Betaflight's reason. With Betaflight you cannot rewind the flight, and the high and low rates of the sim do nothing.

**Use the settings of your own whoop.** Connect the real whoop to Betaflight Configurator, open the *CLI* tab, enter `diff all`, and save the text as `betaflight-air65.txt`. Put the file in the folder of the repository, or for the app in `~/Library/Application Support/SIM001`. The sim takes the PIDs, the filters, the rates and the switches from it when it starts. It leaves out what belongs to the real board, such as pins, ports and the motor protocol.

**Change the settings in the sim.** While the whoop flies in the sim, Betaflight Configurator can connect to it: choose *Manual Selection* and enter `tcp://127.0.0.1:5761`. If another simulator uses this port, the sim prints the port that it uses. The settings that you save stay until `betaflight-air65.txt` changes.

**What the goggles show.** In the FPV view you see what the pilot of the real quadcopter sees: the OSD that Betaflight draws. It shows the name, the flight mode, the throttle, the voltage, the current, the used capacity and the flight timer. The voltage and the current are those of the simulated battery. The readings of the sim and the two stick boxes go away. Press F8 to show them again.

- If you use the settings of your own whoop, the OSD has the layout of your whoop.
- To use the letters of your real OSD, put a font file of Betaflight Configurator, with the name `betaflight.mcm`, in the same folder as `betaflight-air65.txt`.
- If you built Betaflight before the sim had the OSD, run `betaflight/build_native.sh` again. Until then, the FPV view shows the readings of the sim.

### The Seeker 3 and Betaflight

The Seeker 3 uses the same build of Betaflight. In the launcher, choose *SEEKER 3 (BETAFLIGHT)*. Its settings are the tune and the rates of the factory, with the switches of the Air65 II. Thus one radio setup flies the two.

- For the settings of your own Seeker 3, save its `diff all` as `betaflight-seeker3.txt`, in the same folder as `betaflight-air65.txt`. If your drone has other switches, the sim then uses them.
- The sim ignores `yaw_motors_reversed`. The propellers of the simulated Seeker 3 turn out at the front, as from the factory.
- The radio gets the position from the GPS, but Betaflight does not. GPS Rescue does not work in the sim.

To fly the VTOL with the radio, see [[Setting up the TX15]] and [[Flying with a radio]].

### The models on the radio

There is one model for each aircraft, in `domains/teleoperation/edgetx/MODELS`:

| Model | File | Arm | CH8, buttons 1 to 6 |
| --- | --- | --- | --- |
| T1S VTOL | `t1s-vtol.yml` | SE | QHOVER, QLOITER, FBWA, CRUISE, AUTO, QRTL |
| T2 Cruza | `t2-cruza.yml` | SE | The same |
| Seeker 3 | `seeker3.yml` | SE | QHOVER, QLOITER, GUIDED, AUTO, QRTL, QLAND |
| T1S Ranger | `t1s-ranger.yml` | SE | MANUAL, FBWA, CRUISE, AUTO, RTL, LOITER |
| Air65 II | `air65.yml` | SA | None. CH6 is the mode. |
| Seeker 3 BF | `seeker3-betaflight.yml` | SA | None. SB (CH6) is the mode. |

Each model has these screens and alerts:

- The first view shows the battery and the time armed. The Air65 II and the Seeker 3 BF also show the flight mode. The top bar shows the link quality (RQly).
- The last view is the *SIM001FC* widget, which connects the radio to the sim on the serial line. The planes have a view of the channels before it.
- While the aircraft is armed, the radio says *low battery* below 3.5 V a cell, and *critical low battery* below 3.3 V. It warns when the link quality is below 70 %.

In the *Air65 II* and *Seeker 3 BF* models, SB is the mode: up is ANGLE, the middle is HORIZON and down is ACRO. ACRO does not make the aircraft level. The radio warns you when you choose the model and SA, SB or SC is not up, so you start disarmed and in ANGLE.

If the card already has a model with the same name, the program keeps its sticks, switches, rates and trims, and replaces only its screens, timers, alerts, special functions and sensors. The old file goes to `BACKUP/MODELS` on the card. The program tells you when the sticks or switches of your model differ from ours. To get all of our model, add `--replace "Air65 II"`: you then lose your own switches, rates and trims in that model. If your model has another name, add `--as "Air65 II=My whoop"`.

You can also copy a model by hand. EdgeTX lists only the files named `model` and a number, so give the copy a name that is free, for example `model7.yml`.

To change the settings of the real Air65 II from the radio, install the [Betaflight scripts](https://github.com/betaflight/betaflight-tx-lua-scripts/releases/tag/1.8.0) (1.8.0 or newer, for the screen of the TX15). They are not in this repository.

## The commander app of Towers

In [[Towers]] you do not fly. These keys and mouse actions command your drones and move the camera.

| Key or mouse | Action |
| --- | --- |
| 1 to 9 | Select a drone. Hold Shift to add it to the selection. |
| Click a drone or its card | Select it |
| Drag a box on the battlefield | Select the drones in the box |
| Cmd+A or Ctrl+A | Select all your drones |
| Right-click a tower | Send the selected drones to take the tower |
| Right-click the field | Send the selected drones to that point |
| Shift and right-click | Add a point to the route of the selected drones |
| H | HOLD: circle here |
| B | HOME: go back over the base |
| L | LOW: fly low along the lanes, or high again |
| C, then drag | CIRCLE: circle a point at the distance that you drag |
| W / S, A / D (or the arrow keys) | Move the camera |
| Q / E | Turn the camera 45° to the left and to the right |
| Mouse wheel | Move the camera nearer to the ground, or further from it |
| Click the minimap | Look at that point |
| Space | Move the camera to the selected drones |
| Esc | Clear the selection |

## The file controls.cfg

`controls.cfg` holds the mapping for your radio. Each line is `radio.<name> = <axis>, <centre>, <scale>`. The axis is the channel as the sim names it. The scale is 1 or −1, to turn a direction round. The file also has `gamepad.stick_mode`, `gamepad.deadzone` and `gamepad.throttle_rate`, and `radio.names`, a list of name parts that tell the sim which devices are radios. `controls.cfg.example` explains each line.
