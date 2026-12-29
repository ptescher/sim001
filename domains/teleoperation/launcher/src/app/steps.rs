//! The four steps, one screen each: MODE, PLANE (SEAT for a game of Towers), PLACE and READY. Each
//! is a question with a large picture for each answer. The names of the steps, with what was
//! picked, are along the top of the window; BACK, NEXT and LAUNCH are along the bottom.

use super::*;
use gpui::{FontWeight, linear_color_stop, linear_gradient};

/// The picture of a choice, by its button's id (`pictures/`, taken with `pictures/capture.sh`).
fn choice_jpeg(id: &str) -> Option<&'static [u8]> {
    macro_rules! picture {
        ($name:literal) => {
            include_bytes!(concat!("../../pictures/", $name, ".jpg")).as_slice()
        };
    }
    Some(match id {
        "t-sim" => picture!("fly"),
        "t-station" => picture!("station"),
        "t-towers" => visualization_world::picture::TOWERS,
        "plane-t1s-vtol" | "plane-direct" => picture!("vtol"),
        "plane-t2-cruza" => picture!("cruza"),
        "plane-seeker3" => picture!("seeker3"),
        "plane-t1s-ranger" => picture!("ranger"),
        "plane-air65" => picture!("air65"),
        "plane-seeker3-betaflight" => picture!("freestyle"),
        "seat-commander" => picture!("commander"),
        "seat-pilot" => picture!("pilot"),
        "seat-spectator" => picture!("spectator"),
        _ => return None,
    })
}

/// The picture of a choice. Each is read once.
fn choice_picture(id: &str) -> Option<Arc<Image>> {
    static PICTURES: Mutex<BTreeMap<String, Option<Arc<Image>>>> = Mutex::new(BTreeMap::new());
    let read = || Some(Arc::new(Image::from_bytes(ImageFormat::JPEG, choice_jpeg(id)?.to_vec())));
    PICTURES.lock().unwrap().entry(id.to_string()).or_insert_with(read).clone()
}

/// The ids of all the choices with a picture.
fn choice_ids() -> impl Iterator<Item = &'static str> {
    ["t-sim", "t-station", "t-towers", "plane-direct", "seat-commander", "seat-pilot", "seat-spectator"]
        .into_iter()
        .chain(PLANES.iter().chain(&HAND_FLOWN).map(|(_, _, button)| *button))
}

/// A picture that fills the element it is in, or a plain screen where there is none. It is a direct
/// child of that element: inside another one, its own proportions would make it taller.
fn fill(picture: Option<Arc<Image>>) -> gpui::AnyElement {
    match picture {
        Some(p) => img(p)
            .absolute()
            .inset_0()
            .size_full()
            .object_fit(ObjectFit::Cover)
            .rounded(px(PANEL_RADIUS))
            .into_any_element(),
        None => div().absolute().inset_0().bg(c(SCREEN)).rounded(px(PANEL_RADIUS)).into_any_element(),
    }
}

/// The text at the foot of a picture, on a shade that is as tall as the text needs: it reads over
/// any picture, in a window of any size.
fn caption() -> Div {
    div().relative().flex().flex_col().flex_none().p_4().pt(px(56.0)).rounded_b(px(PANEL_RADIUS)).bg(linear_gradient(
        180.0,
        linear_color_stop(c(SCREEN).opacity(0.0), 0.0),
        linear_color_stop(c(SCREEN).opacity(0.88), 0.45),
    ))
}

fn heading(size: f32, text: impl Into<SharedString>) -> Div {
    div().text_size(px(size)).font_weight(FontWeight::BOLD).child(text.into())
}

/// One answer to a step's question: a large picture with its name and what it is.
fn picture_card(id: &'static str, title: &'static str, text: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex()
        .flex_col()
        .justify_end()
        .rounded(px(PANEL_RADIUS))
        .overflow_hidden()
        .cursor_pointer()
        .child(fill(choice_picture(id)))
        .child(
            caption()
                .gap_2()
                .child(heading(20.0, title).text_color(c(if on { GREEN } else { WHITE })))
                .child(div().text_size(px(13.0)).text_color(c(WHITE)).child(text)),
        )
        .child(frame(on))
        .child(recorded(id.into()))
}

/// The frame of a picture, over it: green when it is picked.
fn frame(on: bool) -> Div {
    let f = div().absolute().inset_0().rounded(px(PANEL_RADIUS));
    if on {
        f.border_4().border_color(c(GREEN))
    } else {
        f.border_2().border_color(c(BEZEL_EDGE)).hover(|s| s.border_color(c(GREEN_DIM)))
    }
}

/// A large button along the bottom of the window.
fn big_button(id: &'static str, text: &'static str, style: Style) -> Stateful<Div> {
    button(id, text, style).px_8().py(px(11.0)).text_size(px(18.0)).font_weight(FontWeight::BOLD)
}

/// What a place is, for its large picture.
fn about_place(target: Target, id: &str) -> &'static str {
    match id {
        "map-none" => "A ski town under the peaks, with a chairlift up the slope behind it. A summer day.",
        "scene-winter" => {
            "The same valley on a December afternoon: snow, the sun behind the peaks, and the houses lit up for the holidays."
        }
        "scene-clubhouse" => {
            "Indoors, in the chalet beside the airfield: a great room, a kitchen, a boot room and a gallery. No wind."
        }
        "map-cypress" => "A real place: the gravel airstrip on Cypress Island, Washington.",
        "map-berkeley" => "A real place: the open fields of the park at the Berkeley waterfront, on the bay.",
        "place-towers" => "The valley made for the game. It has five towers, known from the start.",
        "towers-alpine" | "towers-winter" => {
            "Nine towers. They and both bases are somewhere new each game: your drones have to find them."
        }
        _ if target == Target::Towers => "",
        _ => "A real place, from its map.",
    }
}

impl Launcher {
    /// Has every picture decoded (in the background, once), so that no step opens on empty cards.
    pub(super) fn load_pictures(&self, window: &mut Window, cx: &mut Context<Self>) {
        // The whoop has all the places of the sim: the clubhouse is only for the small quadcopters.
        let whoop =
            Choices { target: Target::Sim, flight_controller: false, hand_flown: "air65", ..Choices::default() };
        let towers = Choices { target: Target::Towers, ..Choices::default() };
        let places = [whoop, towers].into_iter().flat_map(|c| place_tiles(&c, &self.maps));
        for p in choice_ids().filter_map(choice_picture).chain(places.filter_map(|t| picture(&t.id))) {
            let _ = p.use_render_image(window, cx);
        }
    }

    /// A button that opens a step.
    fn go_to(button: Stateful<Div>, step: Step, cx: &mut Context<Self>) -> Stateful<Div> {
        button.on_click(cx.listener(move |this, _, _, cx| {
            this.step = step;
            cx.notify();
        }))
    }

    /// The names of the steps along the top of the window, each with what was picked in it.
    pub(super) fn stepper(&self, cx: &mut Context<Self>) -> Div {
        let choices = &self.choices;
        let mut steps = div().flex().flex_1().min_w(px(0.0)).max_w(px(860.0)).gap_2();
        for (i, step) in Step::ALL.into_iter().enumerate() {
            let on = step == self.step;
            let picked = match step {
                Step::Mode => choices.mode_name().to_string(),
                Step::Craft => choices.craft_name().to_string(),
                Step::Place => choices.place_name(),
                Step::Ready => if self.busy() { "Running" } else { "Launch" }.to_string(),
            };
            let name = div()
                .id(step.id())
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .px_3()
                .py(px(5.0))
                .border_b_2()
                .border_color(c(if on { GREEN } else { BEZEL_EDGE }))
                .cursor_pointer()
                .hover(|s| s.bg(c(CONTROL_HOVER)))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(if on { GREEN } else { WHITE }))
                        .child(format!("{} {}", i + 1, step.name(choices.target))),
                )
                .child(div().text_size(px(11.0)).text_color(c(GREY)).truncate().child(picked))
                .child(recorded(step.id().into()));
            steps = steps.child(Self::go_to(name, step, cx));
        }
        steps
    }

    /// The step on screen: its question, and its answers.
    pub(super) fn step_screen(&self, cx: &mut Context<Self>) -> Div {
        let towers = self.choices.target == Target::Towers;
        let (question, body) = match self.step {
            Step::Mode => ("What do you want to start?", self.mode_step(cx)),
            Step::Craft if towers => ("What is your seat in the game?", self.seat_step(cx)),
            Step::Craft => ("Which plane do you fly?", self.plane_step(cx)),
            Step::Place if towers => ("Where do you play?", self.place_step(cx)),
            Step::Place => ("Where do you fly?", self.place_step(cx)),
            Step::Ready => ("Ready to launch", self.ready_step(cx)),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .gap_3()
            .px_2()
            .pt_2()
            .child(heading(26.0, question).flex_none())
            .child(body)
    }

    /// BACK, and NEXT or, on the last step, LAUNCH (STOP while a program runs).
    pub(super) fn step_buttons(&self, cx: &mut Context<Self>) -> Div {
        let back = self.step.back().map(|s| Self::go_to(big_button("back", "BACK", Style::Normal), s, cx));
        let go = match self.step.next() {
            Some(s) => Self::go_to(big_button("next", "NEXT", Style::Active), s, cx),
            None if self.busy() => big_button("stop", "STOP", Style::Danger).on_click(cx.listener(|this, _, _, cx| {
                this.stop();
                cx.notify();
            })),
            None => big_button("launch", "LAUNCH", Style::Active).on_click(cx.listener(|this, _, _, cx| {
                this.launch();
                cx.notify();
            })),
        };
        div().flex().flex_none().justify_between().px_2().pt_2().child(div().children(back)).child(go)
    }

    /// A row of pictures that fills the step.
    fn cards(cards: impl IntoIterator<Item = Stateful<Div>>) -> Div {
        div().flex().flex_1().min_h(px(0.0)).gap_3().children(cards)
    }

    /// A picture that sets something when it is clicked.
    fn pick(
        &self,
        id: &'static str,
        title: &'static str,
        text: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Choices) + 'static,
    ) -> Stateful<Div> {
        picture_card(id, title, text, on).on_click(cx.listener(move |this, _, _, cx| {
            set(&mut this.choices);
            cx.notify();
        }))
    }

    fn column() -> Div {
        div().flex().flex_col().flex_1().min_h(px(0.0)).gap_3()
    }

    fn mode_step(&self, cx: &mut Context<Self>) -> Div {
        let on = |t| self.choices.target == t;
        Self::column().child(Self::cards([
            self.pick(
                "t-sim",
                "FLY",
                "The sim on its own. Fly a plane, a quadcopter or a tiny whoop with your radio, a gamepad or the keys.",
                on(Target::Sim),
                cx,
                |c| c.target = Target::Sim,
            ),
            self.pick(
                "t-station",
                "GROUND STATION",
                "The sim, ArduPilot and the ground control console together. Plan a mission, and watch the plane fly it.",
                on(Target::Station),
                cx,
                |c| c.target = Target::Station,
            ),
            self.pick(
                "t-towers",
                "TOWERS",
                "A game: two teams of five drones fight for radio towers. Command Blue, fly one of its drones, or watch.",
                on(Target::Towers),
                cx,
                |c| c.target = Target::Towers,
            ),
        ]))
    }

    fn plane_step(&self, cx: &mut Context<Self>) -> Div {
        let fc = self.choices.flight_controller;
        let station = self.choices.target == Target::Station;
        let explain = match (station, fc) {
            (false, true) => "The sim starts its own ArduPilot (the native build, or Docker). Fly it with your radio.",
            (false, false) => "No ArduPilot: you fly the plane yourself, or with Betaflight in a quadcopter.",
            (true, true) => "ArduPilot flies the plane, from the console or from your sticks.",
            (true, false) => {
                "The sticks fly the plane through the sim's own modes. ArduPilot still runs for the telemetry, but its outputs are ignored."
            }
        };
        let who = row()
            .flex_none()
            .child(self.choice("fc-on", "WITH ARDUPILOT", fc, cx, |t| t.choices.flight_controller = true))
            .child(self.choice("fc-off", "WITHOUT ARDUPILOT", !fc, cx, |t| t.choices.flight_controller = false))
            .child(note(explain));
        let cards = if fc {
            let about = |id| match id {
                "t2-cruza" => {
                    "The T1-S VTOL's big brother: 1.2 m of span and 3 kg. It takes off straight up on three motors, then flies on its wing."
                }
                "seeker3" => {
                    "The DeepSpace Seeker 3, a light 3 inch quadcopter, with ArduPilot in place of Betaflight."
                }
                _ => {
                    "It takes off straight up, then tilts its two wing motors forward and flies as a plane. Start with this one."
                }
            };
            Vec::from(PLANES.map(|(id, name, button)| {
                self.pick(button, name, about(id), self.choices.plane == id, cx, move |c| c.plane = id)
            }))
        } else if station {
            vec![picture_card("plane-direct", "T1-S VTOL", "Without ArduPilot, the station flies the T1-S VTOL.", true)]
        } else {
            let about = |id| match id {
                "air65" => {
                    "The BETAFPV Air65 II, a 65 mm tiny whoop, in still air and through its FPV camera. The arm switch and the flight modes are the real one's."
                }
                "seeker3-betaflight" => {
                    "The DeepSpace Seeker 3, a 3 inch freestyle quadcopter on a 4S 850 mAh battery: about 7 minutes of cruise, or 4 to 5 of freestyle."
                }
                _ => "The plain plane: no flight controller, MANUAL only. Throw it and fly.",
            };
            Vec::from(HAND_FLOWN.map(|(id, name, button)| {
                self.pick(button, name, about(id), self.choices.hand_flown == id, cx, move |c| c.hand_flown = id)
            }))
        };
        Self::column().child(who).child(Self::cards(cards))
    }

    fn seat_step(&self, cx: &mut Context<Self>) -> Div {
        let seat = self.choices.seat;
        let cards = Self::cards([
            self.pick(
                "seat-commander",
                "COMMANDER",
                "You command Blue from the map: click a drone, then a tower. LOW sends it under the treetops.",
                seat == TowersSeat::Commander,
                cx,
                |c| c.seat = TowersSeat::Commander,
            ),
            self.pick(
                "seat-pilot",
                "PILOT",
                "You fly the second Blue drone from its cockpit. The computer commands both teams and gives you missions, but you decide.",
                seat == TowersSeat::Pilot,
                cx,
                |c| c.seat = TowersSeat::Pilot,
            ),
            self.pick(
                "seat-spectator",
                "SPECTATOR",
                "Two computer commanders play, and you see the whole game, with no fog.",
                seat == TowersSeat::Spectator,
                cx,
                |c| c.seat = TowersSeat::Spectator,
            ),
        ]);
        let red = self.choices.red_computer;
        let options = (seat == TowersSeat::Commander).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_2()
                .child(
                    row()
                        .child(self.choice("red-computer", "RED: COMPUTER", red, cx, |t| t.choices.red_computer = true))
                        .child(self.choice("red-nobody", "RED: NOBODY", !red, cx, |t| t.choices.red_computer = false))
                        .child(self.choice("cams", "DRONE CAMERAS", self.choices.cameras, cx, |t| {
                            t.choices.cameras = !t.choices.cameras
                        })),
                )
                .child(note("RED: NOBODY is a practice game: Red's drones circle over their base. DRONE CAMERAS starts the 3D view of the game, which sends the camera of each of your drones (the first start takes a while to build it)."))
        });
        Self::column().child(cards).children(options)
    }

    /// The place that is picked, large, over a strip of all of them.
    fn place_step(&self, cx: &mut Context<Self>) -> Div {
        let picked = self.picked_place();
        let missing = self.choices.map_needed().filter(|m| !self.busy() && self.pack(m) != Pack::Ready).map(|_| {
            div().text_color(c(AMBER)).child(
                "Its map is not on this computer yet (about 70 MB, some minutes). LAUNCH downloads it before the others, then starts.",
            )
        });
        let large = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .justify_end()
            .overflow_hidden()
            .rounded(px(PANEL_RADIUS))
            .child(fill(picture(&picked)))
            .child(
                caption()
                    .gap_1()
                    .child(heading(30.0, self.choices.place_name()))
                    .child(div().text_size(px(14.0)).child(about_place(self.choices.target, &picked)))
                    .children(missing),
            )
            .child(frame(false));
        Self::column().child(large).child(self.place_strip(&picked, cx))
    }

    /// A picture of each place, side by side; more than fit scroll.
    fn place_strip(&self, picked: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut strip = div().id("places").flex().flex_none().gap_3().overflow_x_scroll();
        for t in self.place_tiles() {
            let id = t.id.clone();
            let caption = t.id.strip_prefix("map-").filter(|m| *m != "none").and_then(|m| self.pack(m).caption());
            strip = strip.child(tile(&t.id, &t.name, caption, t.id == picked).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.choices.pick_place(&id);
                    cx.notify();
                },
            )));
        }
        strip
    }

    /// The id of the picture of the place that is picked.
    fn picked_place(&self) -> String {
        let c = &self.choices;
        match (&c.map, c.scene_flown()) {
            _ if c.target == Target::Towers => c.towers_place.id().into(),
            (Some(m), _) => format!("map-{m}"),
            (None, "winter") => "scene-winter".into(),
            (None, "clubhouse") => "scene-clubhouse".into(),
            (None, _) => "map-none".into(),
        }
    }

    /// All that was picked, over the picture of the place, with the options and the controllers.
    fn ready_step(&self, cx: &mut Context<Self>) -> Div {
        let choices = &self.choices;
        let target = choices.target;
        let craft_picture = match target {
            Target::Towers => format!("seat-{}", choices.craft_name().to_lowercase()),
            Target::Station if !choices.flight_controller => "plane-direct".into(),
            _ => PLANES
                .iter()
                .filter(|_| choices.flight_controller)
                .chain(HAND_FLOWN.iter().filter(|_| !choices.flight_controller))
                .find(|(_, name, _)| *name == choices.craft_name())
                .map_or(String::new(), |(_, _, button)| button.to_string()),
        };
        let panel = |picture: Option<Arc<Image>>, label: &'static str, value: String, text: String| {
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .justify_end()
                .overflow_hidden()
                .rounded(px(PANEL_RADIUS))
                .child(fill(picture))
                .child(
                    caption()
                        .child(div().text_size(px(12.0)).text_color(c(GREEN)).child(label))
                        .child(heading(20.0, value))
                        .child(div().text_size(px(12.0)).child(text)),
                )
                .child(frame(false))
        };
        let mode_id = match target {
            Target::Sim => "t-sim",
            Target::Station => "t-station",
            Target::Towers => "t-towers",
        };
        let plan = div()
            .flex()
            .flex_1()
            .min_h(px(0.0))
            .gap_3()
            .child(panel(choice_picture(mode_id), "MODE", choices.mode_name().into(), String::new()))
            .child(panel(
                choice_picture(&craft_picture),
                Step::Craft.name(target),
                choices.craft_name().into(),
                choices.craft_detail().into(),
            ))
            .child(panel(
                picture(&self.picked_place()),
                "PLACE",
                choices.place_name(),
                if choices.map_needed().is_some_and(|m| self.pack(m) != Pack::Ready) {
                    "LAUNCH downloads its map first".into()
                } else {
                    String::new()
                },
            ));
        let serial = choices.serial_radio().map(|r| {
            let load = if choices.flight_controller && target != Target::Towers {
                "sticks, telemetry and MAVLink"
            } else {
                "sticks and telemetry"
            };
            note(format!(
                "The {} on {} carries the {load}. The model that is chosen on the radio must have the SIM001FC widget on a screen.",
                r.name, r.path
            ))
        });
        let options =
            (target != Target::Towers).then(|| {
                row()
                    .flex_none()
                    .child(self.choice("rt", "RAY TRACING", choices.raytrace, cx, |t| {
                        t.choices.raytrace = !t.choices.raytrace
                    }))
                    .children((target == Target::Sim).then(|| {
                        self.choice("fs", "FULL SCREEN", choices.fullscreen, cx, |t| {
                            t.choices.fullscreen = !t.choices.fullscreen
                        })
                    }))
                    .children((choices.takes_serial() && choices.serial.iter().any(|r| r.radio)).then(|| {
                        self.choice("ser", "TX15 ON SERIAL", choices.use_serial, cx, |t| {
                            t.choices.use_serial = !t.choices.use_serial
                        })
                    }))
                    .children((target == Target::Station).then(|| {
                        self.choice("nb", "SKIP SIM REBUILD", choices.no_build, cx, |t| {
                            t.choices.no_build = !t.choices.no_build
                        })
                    }))
            });
        Self::column()
            .child(plan)
            .children(options)
            .children(serial.map(Div::flex_none))
            .child(self.controller_line(cx).flex_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_has_its_picture() {
        for id in choice_ids() {
            let jpeg = choice_jpeg(id).unwrap_or_else(|| panic!("{id} has no picture"));
            assert!(jpeg.starts_with(&[0xff, 0xd8]), "{id} is a JPEG");
        }
        assert!(choice_jpeg("plane-nowhere").is_none());
    }

    #[test]
    fn every_place_says_what_it_is() {
        let maps = ["berkeley".to_string(), "cypress".to_string()];
        let whoop =
            Choices { target: Target::Sim, flight_controller: false, hand_flown: "air65", ..Choices::default() };
        let towers = Choices { target: Target::Towers, ..Choices::default() };
        let mut ids = vec![];
        for picked in [whoop, towers] {
            for t in place_tiles(&picked, &maps) {
                assert!(!about_place(picked.target, &t.id).is_empty(), "{}", t.name);
                ids.push(t.id);
            }
        }
        assert!(ids.iter().any(|id| id == "scene-clubhouse"));
        assert_ne!(about_place(Target::Sim, "scene-clubhouse"), about_place(Target::Sim, "map-elsewhere"));
    }
}
