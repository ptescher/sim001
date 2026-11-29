//! The tools for Towers games (plans/game-tooling.md): `cargo run --release -p cognition_towers -- COMMAND ...`
//!
//!   towers games    play a batch of games in the arena, a record of each and a summary
//!   towers replay   a page for each record: the map, the drones, the boards, a timeline
//!   towers report   the analysis of records or of a batch, in Markdown
//!   towers video    an MP4 of a record, with overlays
//!
//! A record is what `towers games` and `towers_server --record` write. `towers COMMAND --help`
//! gives each command's arguments.

mod games;
mod replay;
mod report;
mod video;

fn main() {
    let usage = cli::doc(include_str!("main.rs"));
    let mut args = std::env::args();
    let me = args.next().unwrap_or_else(|| "towers".into());
    let rest: Vec<String> = args.collect();
    let Some(command) = rest.first().cloned() else {
        println!("{usage}");
        std::process::exit(2);
    };
    let run: fn(Vec<String>) = match command.as_str() {
        "games" => games::main,
        "replay" => replay::main,
        "report" => report::main,
        "video" => video::main,
        "-h" | "--help" => {
            println!("{usage}");
            return;
        }
        other => {
            eprintln!("towers: {other} is not a command (games, replay, report or video); `towers --help` says more");
            std::process::exit(2);
        }
    };
    // The command's own words, named for its messages: `towers games ...`.
    let name = std::path::Path::new(&me).file_name().map_or("towers".into(), |n| n.to_string_lossy().into_owned());
    run(std::iter::once(format!("{name} {command}")).chain(rest.into_iter().skip(1)).collect());
}
