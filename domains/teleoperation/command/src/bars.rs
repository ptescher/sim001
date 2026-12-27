//! The parts of the bars that change seldom: the top bar, the drones' cards, UNIT and the command
//! card.
//!
//! The window draws at the display's rate, for the battlefield under a moving camera. Each part here
//! is a view of its own that GPUI keeps from one draw to the next ([`gpui::Entity::cached`]): a
//! [`Part`] looks at the app each time the app has news, and is built again only when what it
//! shows is different.

use crate::field::{chip_name, team_name};
use crate::seat::Status;
use crate::ui::{CommanderView, clock, order_text, theme_team, unit_icon};
use gpui::{
    AppContext, ClickEvent, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    Stateful, StatefulInteractiveElement, Styled, WeakEntity, Window, canvas, div, px,
};
use recreation_towers::seat::Join;
use recreation_towers::{Class, Order, Phase, Team};
use teleoperation_battlefield::draw::*;
use teleoperation_battlefield::theme::*;
use teleoperation_battlefield::widgets::{command, panel, recorder};

/// What a part of the bars shows, and how.
pub trait Shows: PartialEq + Default + 'static {
    fn of(app: &CommanderView) -> Self;
    fn build(&self, app: &WeakEntity<CommanderView>) -> Div;
}

/// A part of the bars: built again only when what it shows has changed.
pub struct Part<S> {
    app: WeakEntity<CommanderView>,
    pub shows: S,
}

impl<S: Shows> Part<S> {
    /// The part of the app that `cx` is making.
    pub fn new(cx: &mut Context<CommanderView>) -> Entity<Part<S>> {
        let app = cx.entity();
        cx.new(|cx| {
            cx.observe(&app, |part: &mut Part<S>, app, cx| {
                let shows = S::of(app.read(cx));
                if shows != part.shows {
                    part.shows = shows;
                    cx.notify();
                }
            })
            .detach();
            Part { app: app.downgrade(), shows: S::default() }
        })
    }
}

impl<S: Shows> Render for Part<S> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.shows.build(&self.app)
    }
}

/// `b`, and what the app does when it is clicked.
fn on_click(
    b: Stateful<Div>,
    app: &WeakEntity<CommanderView>,
    act: impl Fn(&mut CommanderView, &ClickEvent) + 'static,
) -> Stateful<Div> {
    let app = app.clone();
    b.on_click(move |ev, _, cx| {
        let _ = app.update(cx, |app, cx| {
            act(app, ev);
            cx.notify();
        });
    })
}

/// The team of the seat, if it has one.
fn team_of(app: &CommanderView) -> Option<Team> {
    match app.seat.join() {
        Join::Command(t) | Join::Compute(t) | Join::Watch(t) | Join::Unit { team: t, .. } => Some(t),
        Join::Spectate => None,
    }
}

/// The chip of a tower.
#[derive(Clone, PartialEq)]
pub struct Chip {
    name: String,
    pub holder: Option<Team>,
    seen: bool,
    /// Its edge is lit: it flashes while both teams are in the circle.
    lit: bool,
}

/// The top bar: the seat, a chip for each tower, the scores and the clock.
#[derive(Default, PartialEq)]
pub struct Top {
    team: Option<Team>,
    seat: String,
    pub chips: Vec<Chip>,
    blue: String,
    red: String,
    game: String,
}

impl Shows for Top {
    fn of(app: &CommanderView) -> Top {
        let s = app.seat.state();
        let seat = match &s.status {
            Status::Connecting => "CONNECTING TO THE GAME SERVER...".to_string(),
            Status::Refused(why) => format!("REFUSED: {why}"),
            Status::Seated(Join::Command(t) | Join::Compute(t)) => format!("{} COMMANDER", team_name(*t)),
            Status::Seated(Join::Watch(t)) => format!("WATCHING {}", team_name(*t)),
            Status::Seated(Join::Spectate) => "SPECTATOR".into(),
            Status::Seated(Join::Unit { team, drone }) => format!("PILOT OF {}{}", team_name(*team), drone + 1),
        };
        let mut chips = vec![];
        let (mut game, mut score) = (String::new(), [0.0, 0.0]);
        if let Some(v) = &s.view {
            let flash = (v.time * 3.0) as i64 % 2 == 0;
            chips.extend(v.towers.iter().map(|t| Chip {
                name: chip_name(t),
                holder: t.holder,
                seen: t.seen,
                lit: t.contested && flash,
            }));
            let state = match v.outcome {
                Some(recreation_towers::Outcome::Won(t)) => format!("{} WINS", team_name(t)),
                Some(recreation_towers::Outcome::Draw) => "DRAW".into(),
                None if v.time == 0.0 => "WAITING FOR GO".into(),
                None => "PLAYING".into(),
            };
            (game, score) = (format!("{}  {}", clock(v.time_left), state), v.score);
        }
        drop(s);
        let held = |t: Team| chips.iter().filter(|c| c.holder == Some(t)).count();
        let blue = format!("BLUE {:.0}  ({} held)", score[0], held(Team::Blue));
        let red = format!("RED {:.0}  ({} held)", score[1], held(Team::Red));
        Top { team: team_of(app), seat, chips, blue, red, game }
    }

    fn build(&self, _: &WeakEntity<CommanderView>) -> Div {
        let chips = div().flex().gap(px(4.0)).children(self.chips.iter().map(|t| {
            let colour = t.holder.map_or(GREY, theme_team);
            div()
                .px(px(6.0))
                .py(px(1.0))
                .text_xs()
                .bg(ca(colour, if t.seen { 0.35 } else { 0.15 }))
                .border_1()
                .border_color(c(if t.lit { AMBER } else { colour }))
                .rounded(px(CONTROL_RADIUS))
                .text_color(c(WHITE))
                .child(t.name.clone())
        }));
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(16.0))
            .px_3()
            .bg(c(BEZEL))
            .border_b_1()
            .border_color(c(BEZEL_EDGE))
            .text_sm()
            .text_color(c(WHITE))
            .child(div().text_color(c(GREY)).child("TOWERS"))
            .child(div().text_color(c(self.team.map_or(WHITE, theme_team))).child(self.seat.clone()))
            .child(chips)
            .child(div().flex_1())
            .child(div().text_color(c(BLUE)).child(self.blue.clone()))
            .child(div().text_color(c(RED)).child(self.red.clone()))
            .child(div().text_color(c(AMBER)).child(self.game.clone()))
    }
}

/// The card of a drone.
#[derive(PartialEq)]
pub struct Card {
    k: usize,
    name: String,
    /// The team's colour, and the icon's: grey when the drone is down or out of contact.
    tint: u32,
    colour: u32,
    pub class: Option<Class>,
    picked: bool,
    state: String,
    order: String,
    tags: String,
}

/// The card of each drone: its icon, its name, its altitude and its order.
#[derive(Default, PartialEq)]
pub struct Cards(pub Vec<Card>);

impl Shows for Cards {
    fn of(app: &CommanderView) -> Cards {
        let s = app.seat.state();
        let Some(v) = &s.view else { return Cards::default() };
        let tint = theme_team(v.team);
        let rules = s.rules.as_ref();
        let battery = rules.is_some_and(|r| r.battery(r.class(0)) > 0.0);
        let card = |d: &recreation_towers::OwnDrone| {
            let mut tags = vec![];
            if d.low {
                tags.push("LOW".to_string());
            }
            if battery {
                tags.push(format!("BAT {:.0} s", d.battery));
            }
            Card {
                k: d.k,
                name: format!("{}{}", &team_name(v.team)[..1], d.k + 1),
                tint,
                colour: if d.linked && d.phase != Phase::Down { tint } else { GREY },
                // The icon of the drone, as in a strategy game: only the PORTRAIT shows a camera.
                class: rules.map(|r| r.class(d.k)),
                picked: app.selected.contains(&d.k),
                state: match d.phase {
                    // No telemetry: the last the drone sent, and how long ago.
                    _ if !d.linked => format!("NO LINK {:.0} s", d.silent),
                    Phase::Flying => format!("{:.0} m", d.alt),
                    Phase::Ground => "GROUND".into(),
                    Phase::Down => "DOWN".into(),
                },
                order: order_text(d.order, v),
                tags: tags.join("  "),
            }
        };
        Cards(v.drones.iter().map(card).collect())
    }

    fn build(&self, app: &WeakEntity<CommanderView>) -> Div {
        let cards = self.0.iter().map(|d| {
            let (k, class, colour) = (d.k, d.class, c(d.colour));
            let tile = div().w(px(118.0)).h(px(66.0)).flex_none().border_1().border_color(c(BEZEL_EDGE)).child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let (x, y, w, h) = rect(b);
                        fill_rect(window, x, y, w, h, c(0x000000));
                        if let Some(class) = class {
                            unit_icon(window, x + w * 0.5, y + h * 0.5, 0.7, class, colour);
                        }
                    },
                )
                .size_full(),
            );
            let card = div()
                .id(SharedString::from(format!("drone-{k}")))
                .relative()
                .w(px(122.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .p(px(1.0))
                .bg(c(if d.picked { ACTIVE_FILL } else { CONTROL }))
                .border_1()
                .border_color(c(if d.picked { d.tint } else { BEZEL_EDGE }))
                .rounded(px(CONTROL_RADIUS))
                .cursor_pointer()
                .hover(|s| s.bg(c(CONTROL_HOVER)))
                .text_xs()
                .child(tile)
                .child(
                    div()
                        .flex()
                        .px_1()
                        .child(div().text_color(c(d.tint)).child(d.name.clone()))
                        .child(div().flex_1())
                        .child(div().text_color(c(WHITE)).child(d.state.clone())),
                )
                .child(div().px_1().text_color(c(GREY)).child(d.order.clone()))
                .child(div().px_1().h(px(14.0)).text_color(c(AMBER)).child(d.tags.clone()))
                .child(recorder(format!("drone-{k}").into()));
            on_click(card, app, move |app, ev| app.select_many(&[k], ev.modifiers().shift))
        });
        let cards = div().flex().flex_wrap().content_start().gap(px(6.0)).p(px(6.0)).children(cards);
        panel("DRONES", cards).size_full()
    }
}

/// UNIT, the details of the first selected drone: its icon and basic stats.
#[derive(Default, PartialEq)]
pub struct Unit(pub Option<Stats>);

#[derive(PartialEq)]
pub struct Stats {
    title: String,
    tint: u32,
    class: Class,
    rows: [(&'static str, String); 6],
}

impl Shows for Unit {
    fn of(app: &CommanderView) -> Unit {
        let s = app.seat.state();
        let stats = || {
            let (v, r) = (s.view.as_ref()?, s.rules.as_ref()?);
            let k = *app.selected.first()?;
            let d = v.drones.iter().find(|d| d.k == k)?;
            let class = r.class(k);
            let state = match d.phase {
                Phase::Flying => "FLYING",
                Phase::Ground => "GROUND",
                Phase::Down => "DOWN",
            };
            let more =
                if app.selected.len() > 1 { format!("  (+{} more)", app.selected.len() - 1) } else { String::new() };
            Some(Stats {
                title: format!("{}{}{more}", &team_name(v.team)[..1], k + 1),
                tint: theme_team(v.team),
                class,
                rows: [
                    ("CLASS", class.name().to_uppercase()),
                    ("WEIGHT", format!("{} on a tower", class.weight())),
                    ("MASS", format!("{:.2} kg", class.mass_kg())),
                    ("SPEED", format!("{:.0} m/s", d.vel.length())),
                    ("ALTITUDE", format!("{:.0} m", d.alt)),
                    ("STATE", format!("{state}{}", if d.low { " LOW" } else { "" })),
                ],
            })
        };
        Unit(stats())
    }

    fn build(&self, _: &WeakEntity<CommanderView>) -> Div {
        let Some(s) = &self.0 else { return div() };
        let (class, tint) = (s.class, s.tint);
        let mut stats = div().flex().flex_col().flex_1().text_xs();
        stats = stats.child(div().text_sm().text_color(c(tint)).child(s.title.clone()));
        for (name, value) in &s.rows {
            stats = stats.child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(div().w(px(58.0)).text_color(c(GREY)).child(*name))
                    .child(div().text_color(c(WHITE)).child(value.clone())),
            );
        }
        let icon = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let (x, y, w, h) = rect(b);
                fill_rect(window, x, y, w, h, c(0x000000));
                unit_icon(window, x + w * 0.5, y + h * 0.5, 1.0, class, c(tint));
            },
        )
        .size_full();
        let unit = div()
            .flex()
            .gap(px(8.0))
            .p_2()
            .child(div().w(px(84.0)).h(px(84.0)).flex_none().border_1().border_color(c(BEZEL_EDGE)).child(icon))
            .child(stats);
        panel("UNIT", unit).size_full()
    }
}

/// The command card: three buttons across, and what to do with the mouse.
#[derive(Default, PartialEq)]
pub struct Commands {
    /// A drone is selected; every one selected flies low; CIRCLE is armed.
    any: bool,
    low: bool,
    circle: bool,
}

/// The width of the buttons of the command card, and of its panel.
const BUTTONS: f32 = 3.0 * 62.0 + 2.0 * 6.0 + 12.0;
pub const COMMANDS: f32 = BUTTONS + 2.0 * BEZEL_PAD + 2.0;

impl Shows for Commands {
    fn of(app: &CommanderView) -> Commands {
        let any = !app.selected.is_empty();
        Commands { any, low: any && app.selected.iter().all(|&k| app.low_of(k)), circle: app.circle.armed() }
    }

    fn build(&self, app: &WeakEntity<CommanderView>) -> Div {
        type Act = fn(&mut CommanderView);
        let buttons: [(_, _, _, _, Act); 7] = [
            ("hold", "HOLD", "H", false, |app| app.give(Order::Hold)),
            ("home", "HOME", "B", false, |app| app.give(Order::Home)),
            ("low", "LOW", "L", self.low, |app| app.toggle_low()),
            ("circle", "CIRCLE", "C", self.circle, |app| app.arm_circle()),
            ("all", "ALL", "^A", false, |app| {
                let all: Vec<usize> = (0..app.drone_count()).collect();
                app.select_many(&all, false);
            }),
            ("focus", "FOCUS", "SPC", false, |app| app.focus_selection()),
            ("none", "NONE", "ESC", false, |app| app.selected.clear()),
        ];
        let buttons = buttons
            .into_iter()
            .map(|(id, name, key, active, act)| on_click(command(id, name, key, active), app, move |app, _| act(app)));
        let card = div().flex().flex_wrap().w(px(BUTTONS)).gap(px(6.0)).p(px(6.0)).children(buttons).child(
            div().w_full().text_xs().text_color(c(GREY)).child(if self.any {
                "Right-click: take a tower, or fly to a point."
            } else {
                "Select a drone: click it, or drag a box."
            }),
        );
        panel("COMMANDS", card).size_full()
    }
}
