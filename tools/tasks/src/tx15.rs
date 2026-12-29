//! Puts the TX15's files from `domains/teleoperation/edgetx` on its SD card: the widgets, the
//! themes, the pictures and one model for each aircraft.
//!
//! EdgeTX lists only the models in files named `model<number>.yml`, so a model of the repository
//! goes to the file that has its name already, or else to the first free number. A model that is
//! on the card keeps what its pilot set (sticks, switches, rates, trims): it gets only the
//! sections in [`SCREENS`], and the task says when its controls are not ours. `--replace MODEL` puts
//! all of our model there. The file that it had goes to `BACKUP/MODELS` on the card.

use std::fs;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};

/// The sections of a model that go together: the screens and the alerts point at the sensors by
/// their number. The timer counts from the arm switch.
const SCREENS: &[&str] = &[
    "timers",
    "logicalSw",
    "customFn",
    "rfAlarms",
    "telemetrySensors",
    "screenData",
    "topbarData",
    "topbarWidgetWidth",
    "view",
];

/// The sections with the sticks and the switches. (Not `flightModeData`: it has the trims.)
const CONTROLS: &[&str] = &["mixData", "limitData", "expoData", "curves", "points"];

const FILES: &[&str] = &[
    "WIDGETS/SIM001FC/main.lua",
    "WIDGETS/FLTMODE/main.lua",
    "IMAGES/T1S_VTOL.png",
    "THEMES/SIM001 Day/theme.yml",
    "THEMES/SIM001 Day/logo.png",
    "THEMES/SIM001 Day/background.png",
    "THEMES/SIM001 Night/theme.yml",
    "THEMES/SIM001 Night/logo.png",
    "THEMES/SIM001 Night/background.png",
];

pub fn run(root: &Path, args: &[String]) -> i32 {
    let mut card = None;
    let mut names = vec![];
    let mut replace = vec![];
    let mut args = args.iter();
    while let Some(a) = args.next() {
        if a == "--as" {
            match args.next().and_then(|v| v.split_once('=')) {
                Some((ours, theirs)) => names.push((ours.to_string(), theirs.to_string())),
                None => return usage("--as takes \"MODEL=NAME ON THE CARD\""),
            }
        } else if a == "--replace" {
            match args.next().filter(|v| !v.starts_with('-')) {
                Some(ours) => replace.push(ours.clone()),
                None => return usage("--replace takes \"MODEL\""),
            }
        } else if card.is_none() && !a.starts_with('-') {
            card = Some(PathBuf::from(a));
        } else {
            return usage(&format!("what is {a}?"));
        }
    }
    let Some(card) = card else { return usage("where is the SD card? (on a Mac, a folder in /Volumes)") };
    match install(&root.join("domains/teleoperation/edgetx"), &card, &names, &replace) {
        Ok(done) => {
            done.iter().for_each(|d| println!("{d}"));
            println!("Done. Eject the card before you unplug the radio.");
            0
        }
        Err(e) => {
            eprintln!("tasks tx15: {e}");
            1
        }
    }
}

fn usage(why: &str) -> i32 {
    eprintln!(
        "tasks tx15: {why}\nusage: tasks tx15 CARD [--as \"MODEL=NAME ON THE CARD\"]... [--replace \"MODEL\"]..."
    );
    2
}

fn install(ours: &Path, card: &Path, names: &[(String, String)], replace: &[String]) -> Result<Vec<String>> {
    if !card.join("MODELS").is_dir() || !card.join("RADIO/radio.yml").is_file() {
        return Err(Error::other(format!("{} is not the SD card of an EdgeTX radio", card.display())));
    }
    // Companion mirrors a radio's card into our folder: the numbered files are that radio's own.
    let mut models = models(&ours.join("MODELS"))?;
    models.retain(|(path, _)| number(path).is_none());
    for from in names.iter().map(|(from, _)| from).chain(replace) {
        if !models.iter().any(|(_, text)| name(text) == *from) {
            return Err(Error::other(format!("there is no model {from} here")));
        }
    }

    let mut done = vec![];
    for file in FILES {
        let to = card.join(file);
        fs::create_dir_all(to.parent().expect("a folder"))?;
        fs::copy(ours.join(file), &to)?;
        // What the radio compiled from the old script.
        let compiled = to.with_extension("luac");
        if file.ends_with(".lua") && compiled.exists() {
            fs::remove_file(compiled)?;
        }
        done.push(file.to_string());
    }

    for (_, text) in models {
        let own = name(&text);
        let wanted = names.iter().find(|(from, _)| *from == own).map_or(own.as_str(), |(_, to)| to);
        let there = self::models(&card.join("MODELS"))?.into_iter().filter(|(p, _)| number(p).is_some());
        let found = there.clone().find(|(_, t)| name(t) == wanted);
        if let Some((path, old)) = found {
            let whole = replace.contains(&own);
            let new = if whole { renamed(&text, wanted) } else { merge(&old, &text) };
            if new != old {
                back_up(card, &path, &old)?;
                fs::write(&path, new)?;
            }
            let what = if whole { "all of our model" } else { "its screens, timer, alerts and sensors" };
            done.push(format!("{} {wanted}: {what}", path.display()));
            if !whole && controls(&old) != controls(&text) {
                done.push(format!(
                    "  {wanted} keeps its own sticks and switches, which differ from ours. To get ours: --replace \"{own}\""
                ));
            }
        } else if wanted != own {
            return Err(Error::other(format!("there is no model {wanted} on the card")));
        } else {
            let used: Vec<u32> = there.filter_map(|(p, _)| number(&p)).collect();
            let free = (1..).find(|n| !used.contains(n)).expect("a number");
            let path = card.join(format!("MODELS/model{free}.yml"));
            fs::write(&path, &text)?;
            done.push(format!("{} {own}: new", path.display()));
        }
    }
    Ok(done)
}

/// The models in a folder, in the order of their file names.
fn models(dir: &Path) -> Result<Vec<(PathBuf, String)>> {
    let mut all = vec![];
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        // A Mac puts its own "._" files on the card.
        if file.ends_with(".yml") && !file.starts_with('.') && file != "labels.yml" {
            all.push((path.clone(), fs::read_to_string(&path)?));
        }
    }
    all.sort();
    Ok(all)
}

/// The number of a file that EdgeTX lists as a model.
fn number(path: &Path) -> Option<u32> {
    path.file_stem()?.to_str()?.strip_prefix("model")?.parse().ok()
}

fn name(model: &str) -> String {
    let line = model.lines().find_map(|l| l.strip_prefix("   name: ")).unwrap_or_default();
    line.trim().trim_matches('"').to_string()
}

/// The model under another name.
fn renamed(model: &str, to: &str) -> String {
    model.replacen(&format!("   name: \"{}\"", name(model)), &format!("   name: \"{to}\""), 1)
}

/// Keeps a model that was on the card, beside the ones that are in the backup already.
fn back_up(card: &Path, path: &Path, text: &str) -> Result<()> {
    let backup = card.join("BACKUP/MODELS");
    fs::create_dir_all(&backup)?;
    let stem = path.file_stem().expect("a file").to_string_lossy();
    let files = (1..).map(|n| if n == 1 { format!("{stem}.yml") } else { format!("{stem}-{n}.yml") });
    let free = files.map(|f| backup.join(f)).find(|f| !f.exists()).expect("a name");
    fs::write(free, text)
}

/// What the sticks and the switches of a model do.
fn controls(model: &str) -> Vec<(&str, String)> {
    let mut all = sections(model);
    all.retain(|(k, _)| CONTROLS.contains(k));
    all
}

/// The sections of a model: each starts at a line that is not indented.
fn sections(model: &str) -> Vec<(&str, String)> {
    let mut all: Vec<(&str, String)> = vec![];
    for line in model.lines() {
        if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
            all.push((line.split(':').next().unwrap_or_default(), String::new()));
        }
        if let Some((_, text)) = all.last_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    all
}

/// The card's model with our [`SCREENS`].
fn merge(card: &str, ours: &str) -> String {
    let ours = sections(ours);
    let mut out = String::new();
    let mut card: Vec<_> = sections(card).into_iter().filter(|(k, _)| !SCREENS.contains(k)).collect();
    // In the order of ours, which is EdgeTX's; what only the card has comes last.
    for (key, text) in &ours {
        if SCREENS.contains(key) {
            out.push_str(text);
        } else if let Some(i) = card.iter().position(|(k, _)| k == key) {
            out.push_str(&card.remove(i).1);
        }
    }
    card.iter().for_each(|(_, text)| out.push_str(text));
    out
}

#[cfg(all(test, target_os = "macos"))]
mod firmware;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// The aircraft with ArduPilot, and their parameters.
    pub(super) const PLANES: [(&str, &str); 4] = [
        ("t1s-ranger", "t1s.parm"),
        ("t1s-vtol", "t1s-vtol.parm"),
        ("t2-cruza", "t2-cruza.parm"),
        ("seeker3", "seeker3.parm"),
    ];

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    pub(super) fn edgetx() -> PathBuf {
        root().join("domains/teleoperation/edgetx")
    }

    pub(super) fn model(id: &str) -> String {
        fs::read_to_string(edgetx().join(format!("MODELS/{id}.yml"))).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn section(model: &str, key: &str) -> String {
        sections(model).into_iter().find(|(k, _)| *k == key).unwrap_or_else(|| panic!("no {key}")).1
    }

    /// The mixer lines of a channel (from 1): source, weight and name.
    pub(super) fn mixes(model: &str, channel: u32) -> Vec<(String, i32, String)> {
        let mixer = section(model, "mixData");
        let value = |mix: &str, key: &str| {
            let line = mix.lines().find_map(|l| l.trim().strip_prefix(&format!("{key}: "))).expect("the key");
            line.trim_matches('"').to_string()
        };
        mixer
            .split(" -\n")
            .skip(1)
            .filter(|m| value(m, "destCh") == (channel - 1).to_string())
            .map(|m| (value(m, "srcRaw"), value(m, "weight").parse().unwrap(), value(m, "name")))
            .collect()
    }

    fn parm(file: &str) -> HashMap<String, u32> {
        let text = fs::read_to_string(root().join("ardupilot").join(file)).unwrap();
        let modes = text.lines().filter(|l| l.starts_with("FLTMODE") && !l.starts_with("FLTMODE_CH"));
        modes.map(|l| l.split_once(' ').unwrap()).map(|(k, v)| (k.into(), v.trim().parse().unwrap())).collect()
    }

    #[test]
    fn every_aircraft_has_a_model_with_the_link_to_the_sim() {
        for a in simulation_aircraft::AIRCRAFT {
            let m = model(a.id);
            let screens = section(&m, "screenData");
            assert!(screens.contains("widgetName: SIM001FC"), "{}: no sticks on the serial line", a.id);
            assert!(screens.contains("widgetName: BattAnalog"), "{}", a.id);
            assert!(m.contains("modelRegistrationID: \"\""), "{}: a radio's own number", a.id);
            // The low battery alert, at 3.5 V a cell, in the sensor's tenths of a volt.
            let cells = (a.params)().battery_cells;
            let low = format!("def: \"tele(10),{}\"", (cells * 35.0) as u32);
            assert!(section(&m, "logicalSw").contains(&low), "{}: {low}", a.id);
        }
    }

    #[test]
    fn the_mode_buttons_are_the_modes_of_the_autopilot() {
        let names: HashMap<u32, &str> = HashMap::from([
            (0, "MANUAL"),
            (5, "FBWA"),
            (7, "CRUISE"),
            (10, "AUTO"),
            (11, "RTL"),
            (12, "LOITER"),
            (15, "GUIDED"),
            (18, "QHOVER"),
            (19, "QLOITER"),
            (20, "QLAND"),
            (21, "QRTL"),
        ]);
        for (id, file) in PLANES {
            let (m, parm) = (model(id), parm(file));
            let buttons = mixes(&m, 8);
            assert_eq!(buttons.len(), 6, "{id}");
            for (i, (_, weight, label)) in buttons.iter().enumerate() {
                let pwm = (1500.0 + *weight as f32 * 5.12) as u16;
                assert_eq!(simulation_aircraft::rc_mode_slot(pwm), i, "{id}: button {}", i + 1);
                let mode = names[&parm[&format!("FLTMODE{}", i + 1)]];
                assert_eq!(*label, mode[..mode.len().min(6)], "{id}: button {}", i + 1);
            }
            assert_eq!(mixes(&m, 5)[0].0, "SE", "{id}: the arm switch");
        }
    }

    /// Betaflight reads SA to SD on channels 5 to 8, and the radio warns if one is not up at the start:
    /// disarmed, in ANGLE. The whoop and the Seeker 3 have the same switches.
    #[test]
    fn the_switches_are_the_ones_betaflight_reads() {
        for id in ["air65", "seeker3-betaflight"] {
            let m = model(id);
            for (channel, switch) in [(5, "SA"), (6, "SB"), (7, "SC"), (8, "SD")] {
                let [(source, weight, _)] = &mixes(&m, channel)[..] else { panic!("{id}: channel {channel}") };
                assert_eq!((source.as_str(), *weight), (switch, 100), "{id}: channel {channel}");
            }
            for switch in ["SA", "SB", "SC"] {
                let up = format!("{switch}:\n      pos: up");
                assert!(section(&m, "switchWarning").contains(&up), "{id}: {switch}");
            }
        }
    }

    /// The flight controller has the rates, and the sticks go all the way.
    #[test]
    fn the_sticks_of_every_model_go_all_the_way() {
        for a in simulation_aircraft::AIRCRAFT {
            let sticks = section(&model(a.id), "expoData");
            let values = |key: &str| -> Vec<String> {
                sticks.lines().filter_map(|l| l.trim().strip_prefix(key)).map(|v| v.trim().to_string()).collect()
            };
            assert_eq!(values("weight:"), ["100"; 4], "{}", a.id);
            assert_eq!(values("offset:"), ["0"; 4], "{}", a.id);
            assert_eq!(values("value:"), ["0"; 4], "{}: expo", a.id);
        }
    }

    /// An SD card with a pilot's own whoop on it, and that model.
    fn card(test: &str) -> (PathBuf, &'static str) {
        let card = std::env::temp_dir().join(format!("tx15-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&card);
        fs::create_dir_all(card.join("MODELS")).unwrap();
        fs::create_dir_all(card.join("RADIO")).unwrap();
        fs::write(card.join("RADIO/radio.yml"), "").unwrap();
        let old = "semver: 2.12.4\r\nheader: \r\n   name: \"My whoop\"\r\nmixData: \r\n -\r\n   weight: 42\r\nscreenData: \r\n   0:\r\n      LayoutId: Old\r\nview: 3\r\n";
        fs::write(card.join("MODELS/model2.yml"), old).unwrap();
        (card, old)
    }

    #[test]
    fn a_model_on_the_card_keeps_its_sticks_and_gets_the_screens() {
        let (card, old) = card("keeps");
        fs::write(card.join("MODELS/._model2.yml"), [0xff, 0xfe]).unwrap();
        let names = [("Air65 II".to_string(), "My whoop".to_string())];

        install(&edgetx(), &card, &names, &[]).unwrap();
        let whoop = fs::read_to_string(card.join("MODELS/model2.yml")).unwrap();
        assert!(whoop.contains("weight: 42") && whoop.contains("My whoop") && !whoop.contains("LayoutId: Old"));
        assert_eq!(section(&whoop, "screenData"), section(&model("air65"), "screenData"));
        assert_eq!(fs::read_to_string(card.join("BACKUP/MODELS/model2.yml")).unwrap(), old);

        // The others took the free numbers, and a second time changes nothing.
        let files = || self::models(&card.join("MODELS")).unwrap();
        let first = files();
        assert_eq!(first.len(), 6);
        assert!(first.iter().all(|(p, _)| number(p).is_some()));
        install(&edgetx(), &card, &names, &[]).unwrap();
        assert_eq!(files(), first);
        assert_eq!(fs::read_to_string(card.join("BACKUP/MODELS/model2.yml")).unwrap(), old);
        fs::remove_dir_all(&card).unwrap();
    }

    /// Companion mirrors a radio's card into our folder, with that radio's own models.
    #[test]
    fn a_radios_own_models_in_our_folder_stay_off_the_card() {
        let dir = std::env::temp_dir().join(format!("tx15-mirror-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (ours, card) = (dir.join("ours"), dir.join("card"));
        for file in FILES {
            let to = ours.join(file);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, "").unwrap();
        }
        fs::create_dir_all(ours.join("MODELS")).unwrap();
        fs::write(ours.join("MODELS/air65.yml"), model("air65")).unwrap();
        fs::write(ours.join("MODELS/model1.yml"), "header: \n   name: \"Someone's\"\n").unwrap();
        fs::create_dir_all(card.join("MODELS")).unwrap();
        fs::create_dir_all(card.join("RADIO")).unwrap();
        fs::write(card.join("RADIO/radio.yml"), "").unwrap();

        install(&ours, &card, &[], &[]).unwrap();
        let names: Vec<_> = models(&card.join("MODELS")).unwrap().iter().map(|(_, t)| name(t)).collect();
        assert_eq!(names, ["Air65 II"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A model whose controls are not ours stays so, and the task says it. With ours, it says nothing.
    #[test]
    fn it_says_which_controls_it_kept() {
        let (card, _) = card("says");
        let names = [("Air65 II".to_string(), "My whoop".to_string())];
        let done = install(&edgetx(), &card, &names, &[]).unwrap();
        let kept: Vec<_> = done.iter().filter(|d| d.contains("differ from ours")).collect();
        assert_eq!(kept.len(), 1, "{done:?}");
        assert!(kept[0].contains("My whoop") && kept[0].contains("--replace \"Air65 II\""), "{}", kept[0]);

        // The radio saves the trims in the model: they are no other controls.
        let ranger = self::models(&card.join("MODELS")).unwrap().into_iter().find(|(_, t)| *t == model("t1s-ranger"));
        let (path, text) = ranger.unwrap();
        fs::write(
            &path,
            text.replacen(
                "flightModeData: \n   0:\n",
                "flightModeData: \n   0:\n      trim: \n         1:\n            value: 9\n",
                1,
            ),
        )
        .unwrap();
        assert_ne!(fs::read_to_string(&path).unwrap(), text);
        let done = install(&edgetx(), &card, &names, &[]).unwrap();
        assert_eq!(done.iter().filter(|d| d.contains("differ from ours")).count(), 1, "{done:?}");
        fs::remove_dir_all(&card).unwrap();
    }

    /// `--replace` puts all of our model there, under the name that it has on the card. Each file that
    /// was there stays in the backup, and the other models are left alone.
    #[test]
    fn replace_takes_all_of_our_model() {
        let (card, old) = card("replace");
        let names = [("Air65 II".to_string(), "My whoop".to_string())];
        let replace = ["Air65 II".to_string()];
        let whoop = card.join("MODELS/model2.yml");
        let ours = model("air65").replace("name: \"Air65 II\"", "name: \"My whoop\"");
        let done = install(&edgetx(), &card, &names, &replace).unwrap();
        assert_eq!(fs::read_to_string(&whoop).unwrap(), ours);
        assert!(!done.iter().any(|d| d.contains("differ from ours")), "{done:?}");

        // The pilot changes it, and replaces it again: both files are in the backup.
        let second = ours.replace("weight: 100", "weight: 60");
        fs::write(&whoop, &second).unwrap();
        install(&edgetx(), &card, &names, &replace).unwrap();
        assert_eq!(fs::read_to_string(&whoop).unwrap(), ours);
        let backups: Vec<_> = fs::read_dir(card.join("BACKUP/MODELS")).unwrap().flatten().collect();
        let mut backups: Vec<_> = backups.iter().map(|e| fs::read_to_string(e.path()).unwrap()).collect();
        backups.sort();
        let mut want = [old.to_string(), second];
        want.sort();
        assert_eq!(backups, want);

        assert!(install(&edgetx(), &card, &[], &["No such".to_string()]).is_err());
        fs::remove_dir_all(&card).unwrap();
    }
}
