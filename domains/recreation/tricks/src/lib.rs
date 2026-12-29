//! Tricks: lessons that lead a pilot through each aerobatic figure, and two games with them.
//!
//! Everything here only watches: it reads where the plane is and how it points, and says what to
//! do and what it saw. It has no way to touch the plane or the world. The host (the sim) shows
//! what it says over the view.

mod demo;
mod judge;
mod lessons;

pub use demo::{Demo, Hold, POSES, Pose};
pub use judge::{By, Call, Figure, Flown, HOLD, Judge};
pub use lessons::{Step, Until};

use glam::{Quat, Vec3};

/// What flies the tricks: it sets how high and how large they are, and which there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Craft {
    Plane,
    /// A freestyle quadcopter, such as the Seeker 3.
    Quad,
    /// A tiny quadcopter, such as the Air65 II.
    Whoop,
}

impl Craft {
    /// Its tricks are this large, next to a plane's.
    pub fn size(self) -> f32 {
        match self {
            Craft::Plane => 1.0,
            Craft::Quad => 0.4,
            Craft::Whoop => 0.15,
        }
    }

    /// The tricks of the lessons, from easy to hard.
    pub fn tricks(self) -> &'static [Trick] {
        match self {
            Craft::Plane => {
                &[Trick::Roll, Trick::Loop, Trick::Inverted, Trick::Immelmann, Trick::SplitS, Trick::HalfCuban]
            }
            // (Their propellers only push up: they can't stay upside down.)
            Craft::Quad | Craft::Whoop => &[Trick::Roll, Trick::Loop, Trick::FrontFlip, Trick::SplitS],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trick {
    Roll,
    DoubleRoll,
    Loop,
    /// A loop with the nose going down first.
    FrontFlip,
    /// Level flight upside down.
    Inverted,
    /// A half loop up, then a half roll.
    Immelmann,
    /// A half roll, then a half loop down.
    SplitS,
    /// Five eighths of a loop, a half roll on the way down, and out level.
    HalfCuban,
}

impl Trick {
    pub fn name(self, craft: Craft) -> &'static str {
        match (self, craft) {
            (Trick::Roll, _) => "ROLL",
            (Trick::DoubleRoll, _) => "DOUBLE ROLL",
            (Trick::Loop, Craft::Plane) => "LOOP",
            (Trick::Loop, _) => "BACK FLIP",
            (Trick::FrontFlip, Craft::Plane) => "OUTSIDE LOOP",
            (Trick::FrontFlip, _) => "FRONT FLIP",
            (Trick::Inverted, _) => "INVERTED FLIGHT",
            (Trick::Immelmann, _) => "IMMELMANN",
            (Trick::SplitS, _) => "SPLIT S",
            (Trick::HalfCuban, _) => "HALF CUBAN EIGHT",
        }
    }

    /// What three stars of it are worth in FREESTYLE.
    fn points(self) -> f32 {
        match self {
            Trick::Roll | Trick::Loop => 100.0,
            Trick::DoubleRoll | Trick::Inverted => 150.0,
            Trick::FrontFlip | Trick::Immelmann | Trick::SplitS => 200.0,
            Trick::HalfCuban => 300.0,
        }
    }

    /// How high to start it (m above the ground).
    pub fn height(self, craft: Craft) -> f32 {
        let plane = match self {
            Trick::Roll | Trick::DoubleRoll | Trick::Loop | Trick::Immelmann => 25.0,
            Trick::HalfCuban | Trick::Inverted => 35.0,
            Trick::FrontFlip | Trick::SplitS => 50.0,
        };
        match craft {
            Craft::Plane => plane,
            Craft::Quad | Craft::Whoop => (plane * craft.size()).max(4.0).round(),
        }
    }
}

/// The plane, as the judge sees it. (World: +Y up. Plane: -Z ahead, +X right, +Y up.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub pos: Vec3,
    pub rot: Quat,
    /// Metres above the ground.
    pub agl: f32,
    /// In the air: not in the hand, on the ground or crashed.
    pub flying: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One trick after the other, step by step.
    Lessons,
    /// The game calls a trick, and the pilot flies it before the time is up.
    Calls,
    /// Ninety seconds for as many points as there are in them.
    Freestyle,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Lessons, Mode::Calls, Mode::Freestyle];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Lessons => "TRICK LESSONS",
            Mode::Calls => "CALL-OUTS",
            Mode::Freestyle => "FREESTYLE",
        }
    }
}

/// How long the pilot has for the first call, how much less for each next one, and the least (s).
pub const FIRST_CALL: f32 = 25.0;
const QUICKER: f32 = 1.0;
const QUICKEST: f32 = 12.0;
/// This many misses end CALL-OUTS.
pub const MISSES: u32 = 3;
/// How long FREESTYLE is (s).
pub const FREESTYLE: f32 = 90.0;
/// A trick this soon after the last one (s) is a link of the chain.
const LINKED: f32 = 5.0;
/// How long the middle of the view says what the judge saw (s).
const SAID_FOR: f32 = 3.0;

/// The lessons or a game, as they are now.
#[derive(Clone, Debug)]
pub struct Class {
    pub mode: Mode,
    pub craft: Craft,
    judge: Judge,
    /// Which lesson, and the step it is at.
    lesson: usize,
    step: usize,
    /// The best stars of each lesson flown.
    pub stars: Vec<u8>,
    /// CALL-OUTS: the trick called, the time left for it, whether its clock runs, and the misses.
    called: Trick,
    left: f32,
    running: bool,
    pub misses: u32,
    /// The time that the next call has.
    allowed: f32,
    /// The tricks flown, in order (as called, in CALL-OUTS).
    pub flown: Vec<Flown>,
    pub score: u32,
    /// FREESTYLE: its clock, when the last trick was, and the tricks in a row.
    pub time: f32,
    last_trick: f32,
    chain: u32,
    started: bool,
    pub over: bool,
    /// What the judge said, and how long ago.
    said: Option<(String, f32)>,
    /// Where the next trick starts: the plane's place and heading, when it was last calm.
    start: Option<(Vec3, Vec3)>,
    was_flying: bool,
    agl: f32,
    random: u32,
}

impl Class {
    /// `seed` picks the order of the calls.
    pub fn new(mode: Mode, craft: Craft, seed: u32) -> Class {
        let mut c = Class {
            mode,
            craft,
            judge: Judge::new(craft),
            lesson: 0,
            step: 0,
            stars: vec![],
            called: craft.tricks()[0],
            left: FIRST_CALL,
            running: false,
            misses: 0,
            allowed: FIRST_CALL,
            flown: vec![],
            score: 0,
            time: 0.0,
            last_trick: f32::NEG_INFINITY,
            chain: 0,
            started: false,
            over: false,
            said: None,
            start: None,
            was_flying: false,
            agl: 0.0,
            random: seed | 1,
        };
        c.call_another();
        c
    }

    /// The trick to fly now, if the game names one.
    pub fn wanted(&self) -> Option<Trick> {
        match self.mode {
            _ if self.over => None,
            Mode::Lessons => self.craft.tricks().get(self.lesson).copied(),
            Mode::Calls => Some(self.called),
            Mode::Freestyle => None,
        }
    }

    /// Which step of the lesson the pilot is at, from 0.
    pub fn step_number(&self) -> usize {
        self.step
    }

    fn say(&mut self, what: String) {
        self.said = Some((what, 0.0));
    }

    fn call_another(&mut self) {
        let before = self.called;
        while self.called == before {
            self.random ^= self.random << 13;
            self.random ^= self.random >> 17;
            self.random ^= self.random << 5;
            let tricks = self.craft.tricks();
            self.called = tricks[self.random as usize % tricks.len()];
        }
        self.left = self.allowed;
        self.running = false;
    }

    /// Looks at the plane `dt` seconds after the last look.
    pub fn watch(&mut self, plane: &Plane, dt: f32) {
        if let Some((_, age)) = &mut self.said {
            *age += dt;
        }
        self.said.take_if(|(_, age)| *age > SAID_FOR);
        if self.over {
            return;
        }
        self.agl = plane.agl;
        let call = self.judge.watch(plane, dt);
        let fell = self.was_flying && !plane.flying;
        self.was_flying = plane.flying;
        if self.judge.calm() {
            self.start = Some((plane.pos, judge::flat(plane.rot * Vec3::NEG_Z)));
        } else if !plane.flying {
            self.start = None;
        }
        match self.mode {
            Mode::Lessons => self.teach(plane, call),
            Mode::Calls => self.call_out(call, fell, dt),
            Mode::Freestyle => self.freestyle(plane, call, dt),
        }
    }

    fn teach(&mut self, plane: &Plane, call: Option<Call>) {
        let Some(trick) = self.wanted() else { return };
        let name = trick.name(self.craft);
        match call {
            Some(Call::Flown(f)) if f.trick == trick => {
                self.flown.push(f);
                self.stars.push(f.stars);
                self.say(format!("{name}!  {}", show_stars(f.stars)));
                self.lesson += 1;
                self.step = 0;
                self.over = self.lesson == self.craft.tricks().len();
                return;
            }
            Some(Call::Flown(f)) => {
                self.say(format!("That was: {}. Now fly: {name}", f.trick.name(self.craft)));
                self.step = 0;
            }
            Some(Call::Unknown) => {
                self.say(format!("Not quite: {name} again"));
                self.step = 0;
            }
            Some(Call::Nothing) => self.step = 0,
            None => {}
        }
        if !plane.flying {
            self.step = 0;
            return;
        }
        let steps = lessons::steps(trick, self.craft);
        // (The last step is the trick itself: only the judge ends it.)
        while self.step + 1 < steps.len()
            && steps[self.step].until.reached(&self.judge, plane, trick.height(self.craft))
        {
            self.step += 1;
        }
    }

    fn call_out(&mut self, call: Option<Call>, fell: bool, dt: f32) {
        // The clock of a call starts when the plane is where the trick can start.
        self.running |= self.judge.calm() && self.agl >= self.called.height(self.craft);
        let name = self.called.name(self.craft);
        if let Some(Call::Flown(f)) = call {
            if f.trick == self.called {
                self.flown.push(f);
                self.score += f.stars as u32;
                self.say(format!("{name}!  {}", show_stars(f.stars)));
                self.allowed = (self.allowed - QUICKER).max(QUICKEST);
                self.call_another();
                return;
            }
            self.say(format!("That was: {}. The call is: {name}", f.trick.name(self.craft)));
        }
        if self.running {
            self.left -= dt;
        }
        // (A trick under way when the time runs out still counts.)
        let late = self.left <= 0.0 && self.judge.figure.is_none_or(|f| f.inverted.is_none());
        if late || (fell && self.running) {
            self.misses += 1;
            self.say(format!("Missed: {name}"));
            self.over = self.misses == MISSES;
            self.call_another();
        }
    }

    fn freestyle(&mut self, plane: &Plane, call: Option<Call>, dt: f32) {
        self.started |= plane.flying;
        if !self.started {
            return;
        }
        self.time = (self.time + dt).min(FREESTYLE);
        if let Some(Call::Flown(f)) = call {
            let before = self.flown.iter().filter(|b| b.trick == f.trick).count();
            self.chain = if self.time - self.last_trick < LINKED { self.chain + 1 } else { 0 };
            self.last_trick = self.time;
            let points =
                f.trick.points() * f.stars as f32 / 3.0 / (before + 1) as f32 * (1.0 + 0.25 * self.chain as f32);
            let points = points.round() as u32;
            self.score += points;
            self.flown.push(f);
            let chain = if self.chain > 0 { format!("  CHAIN x{}", self.chain + 1) } else { String::new() };
            self.say(format!("{}  {}  +{points}{chain}", f.trick.name(self.craft), show_stars(f.stars)));
        }
        self.over = self.time >= FREESTYLE;
    }

    /// The line to fly for the trick that is wanted, in the world: from the plane while it flies
    /// level, and where the trick began once it has.
    pub fn line(&self) -> Option<Vec<Vec3>> {
        let (from, ahead) = self.start?;
        let trick = self.wanted()?;
        let right = ahead.cross(Vec3::Y);
        let r = lessons::RADIUS * self.craft.size();
        Some(
            lessons::line(trick)
                .iter()
                .map(|p| from + (ahead * (p.z + 0.5) + Vec3::Y * p.y + right * p.x) * r)
                .collect(),
        )
    }

    /// The picture that goes with the prompt: the whole trick until the plane is ready for it, then
    /// the step to fly now.
    pub fn demo(&self) -> Option<Demo> {
        let trick = self.wanted().filter(|_| self.was_flying)?;
        let step = (self.mode == Mode::Lessons && self.step > 0).then_some(self.step);
        Some(Demo { trick, craft: self.craft, step })
    }

    /// What the middle of the view says: what the judge just saw, else what to do now.
    pub fn prompt(&self) -> Option<String> {
        if let Some((said, _)) = &self.said {
            return Some(said.clone());
        }
        let trick = self.wanted()?;
        let name = trick.name(self.craft);
        if !self.was_flying {
            return None;
        }
        let height = trick.height(self.craft);
        match self.mode {
            Mode::Lessons => Some(lessons::steps(trick, self.craft)[self.step].say(height)),
            Mode::Calls if self.running => Some(format!("{name}!  {:.0}", self.left.max(0.0).ceil())),
            Mode::Calls => Some(format!("Next: {name}. Fly level at {height:.0} m or higher")),
            Mode::Freestyle => None,
        }
    }

    /// What the game panel says.
    pub fn panel(&self) -> String {
        let mut lines = vec![self.mode.name().to_string()];
        match self.mode {
            Mode::Lessons => {
                for (i, t) in self.craft.tricks().iter().enumerate() {
                    let mark = match self.stars.get(i) {
                        Some(&s) => show_stars(s),
                        None if i == self.lesson => "<".into(),
                        None => String::new(),
                    };
                    lines.push(format!("{} {:<16} {mark}", i + 1, t.name(self.craft)));
                }
                if let Some(trick) = self.wanted() {
                    // To read before the flight: in the air the middle of the view has the step to do.
                    if !self.was_flying {
                        lines.push(String::new());
                        let steps = lessons::steps(trick, self.craft).iter();
                        lines.extend(
                            steps.enumerate().map(|(i, s)| format!("{} {}", i + 1, s.say(trick.height(self.craft)))),
                        );
                    }
                } else {
                    let all: u32 = self.stars.iter().map(|&s| s as u32).sum();
                    lines.push(format!("ALL DONE: {all} of {} stars", 3 * self.stars.len()));
                }
            }
            Mode::Calls => {
                lines.push(format!("TRICKS {}  STARS {}", self.flown.len(), self.score));
                lines.push(format!("MISSES {}/{MISSES}", self.misses));
                if self.over {
                    lines.push(format!("OVER: {} tricks", self.flown.len()));
                }
            }
            Mode::Freestyle => {
                lines.push(if self.started {
                    format!("{:.0} s left", (FREESTYLE - self.time).ceil())
                } else {
                    "TAKE OFF".into()
                });
                lines.push(format!("SCORE {}", self.score));
                let from = self.flown.len().saturating_sub(5);
                lines.extend(
                    self.flown[from..].iter().map(|f| format!("{} {}", f.trick.name(self.craft), show_stars(f.stars))),
                );
                if self.over {
                    lines.push(format!("TIME! {} points", self.score));
                }
            }
        }
        lines.join("\n")
    }
}

/// Stars, in letters that every font has.
fn show_stars(n: u8) -> String {
    "*".repeat(n as usize)
}

#[cfg(test)]
mod testing;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Flyer;

    fn class(mode: Mode, craft: Craft) -> Flyer {
        let mut f = Flyer::new(craft);
        f.class = Some(Class::new(mode, craft, 7));
        f.straight(1.0);
        f
    }

    /// Flown one after the other, the lessons are done, every trick of every craft.
    #[test]
    fn the_lessons_go_through_every_trick() {
        for craft in [Craft::Plane, Craft::Quad, Craft::Whoop] {
            let mut f = class(Mode::Lessons, craft);
            for (i, &t) in craft.tricks().iter().enumerate() {
                assert_eq!(f.class().wanted(), Some(t));
                f.fly(t);
                assert_eq!(f.class().stars.len(), i + 1, "{craft:?} {t:?}: {:?}", f.calls);
            }
            assert!(f.class().over);
            assert!(f.class().panel().contains("ALL DONE"), "{}", f.class().panel());
        }
    }

    /// The steps lead through a loop as it is flown.
    #[test]
    fn the_steps_follow_the_plane_through_a_loop() {
        let mut f = class(Mode::Lessons, Craft::Plane);
        f.fly(Trick::Roll);
        let mut at = vec![f.class().step_number()];
        for _ in 0..3 {
            f.pitch(100.0);
            at.push(f.class().step_number());
        }
        assert_eq!(at, [1, 2, 3, 4]);
        f.pitch(60.0);
        f.straight(1.0);
        assert_eq!(f.class().wanted(), Some(Trick::Inverted));
    }

    /// Another trick, or none, and the lesson starts again.
    #[test]
    fn a_lesson_waits_for_its_own_trick() {
        let mut f = class(Mode::Lessons, Craft::Plane);
        f.fly(Trick::Loop);
        assert_eq!(f.class().wanted(), Some(Trick::Roll));
        assert_eq!(f.class().prompt().unwrap(), "That was: LOOP. Now fly: ROLL");
        f.roll(180.0);
        f.roll(-180.0);
        f.straight(0.5);
        assert_eq!(f.class().prompt().unwrap(), "Not quite: ROLL again");
    }

    /// Too low, the lesson asks for height first.
    #[test]
    fn a_lesson_starts_high_enough() {
        let mut f = Flyer::new(Craft::Plane);
        f.plane.agl = 10.0;
        f.class = Some(Class::new(Mode::Lessons, Craft::Plane, 1));
        f.straight(1.0);
        assert_eq!(f.class().step_number(), 0);
        assert_eq!(f.class().prompt().unwrap(), "Fly level at 25 m or higher");
        assert!(!f.class().panel().contains("Centre the stick"), "in the air the prompt has the step");
        f.plane.flying = false;
        f.straight(0.1);
        assert!(f.class().panel().contains("5 Wings level: centre the stick"), "{}", f.class().panel());
    }

    #[test]
    fn three_missed_calls_end_the_game() {
        let mut f = class(Mode::Calls, Craft::Plane);
        for n in 1..=4 {
            let t = f.class().wanted().unwrap();
            f.fly(t);
            assert_eq!(f.class().flown.len(), n, "{t:?}");
            assert_ne!(f.class().wanted(), Some(t), "never the same twice in a row");
        }
        f.straight(2.5 * FIRST_CALL);
        assert_eq!((f.class().misses, f.class().over), (2, false));
        f.straight(FIRST_CALL);
        assert_eq!((f.class().misses, f.class().over), (3, true));
        assert!(f.class().panel().contains("OVER: 4 tricks"));
    }

    #[test]
    fn a_crash_is_a_miss() {
        let mut f = class(Mode::Calls, Craft::Plane);
        f.plane.flying = false;
        f.straight(60.0);
        assert_eq!(f.class().misses, 1, "one, however long it lies there");
    }

    /// Repeats are worth less, and tricks one after the other more.
    #[test]
    fn freestyle_pays_for_variety_and_chains() {
        let mut f = class(Mode::Freestyle, Craft::Plane);
        let paid = |f: &mut Flyer, t| {
            let before = f.class().score;
            f.fly(t);
            f.class().score - before
        };
        assert_eq!(paid(&mut f, Trick::Roll), 100);
        f.straight(6.0);
        assert_eq!(paid(&mut f, Trick::Roll), 50);
        assert_eq!(paid(&mut f, Trick::Loop), 125, "chained");
        f.straight(FREESTYLE);
        assert!(f.class().over);
        let last = f.class().score;
        f.fly(Trick::Roll);
        assert_eq!(f.class().score, last, "after the end nothing counts");
        assert!(f.class().panel().contains("TIME! 275 points"));
    }

    /// The line goes with the plane while it is level, and stays where the trick began.
    #[test]
    fn the_line_stays_where_the_trick_began() {
        let mut f = class(Mode::Lessons, Craft::Plane);
        let a = f.class().line().unwrap()[0];
        f.straight(1.0);
        let b = f.class().line().unwrap()[0];
        assert!(a.distance(b) > 10.0);
        f.roll(180.0);
        assert!(f.class().line().unwrap()[0].distance(b) < 1.0);
    }
}
