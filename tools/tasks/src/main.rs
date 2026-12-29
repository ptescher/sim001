//! The project's chores, in Rust:
//!
//!   cargo run --release -p sim001_tasks -- docs [--no-sitl]      every acceptance runner but the console's, then the manual
//!   cargo run --release -p sim001_tasks -- console [--only TEXT] the console's own suite (hours), then the manual
//!   cargo run --release -p sim001_tasks -- pack-docs             the manual's results and screenshots, for Pages
//!   cargo run --release -p sim001_tasks -- bench [--scene NAME]... [--view NAME]... [--scale F] [--settle S] [--gpu] [--keep] [--out DIR]
//!                                                                the renderer's benchmark: each scene's views, and with --gpu their passes
//!   cargo run --release -p sim001_tasks -- tx15 CARD [--as "MODEL=NAME"]... [--replace "MODEL"]... the TX15's models, widgets and themes, to its SD card
//!
//! The runners ask for what they need from outside (ArduPilot, Docker) through the expectation
//! framework's services, so there is nothing to start here.

mod bench;
mod docs;
mod limit;
mod pack;
mod tx15;

fn main() {
    let args: Vec<String> = cli::args(&cli::doc(include_str!("main.rs"))).into_iter().skip(1).collect();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("the checkout");
    let code = match args.first().map(String::as_str) {
        Some("docs") => docs::run(&root, args.iter().any(|a| a == "--no-sitl")),
        Some("console") => {
            let only = args.iter().position(|a| a == "--only").and_then(|i| args.get(i + 1)).map(String::as_str);
            docs::run_console(&root, only)
        }
        Some("pack-docs") => pack::run(&root),
        Some("bench") => match bench::Options::parse(&args[1..], &root) {
            Ok(o) => bench::run(&root, &o),
            Err(e) => {
                eprintln!("tasks bench: {e}");
                2
            }
        },
        Some("tx15") => tx15::run(&root, &args[1..]),
        _ => {
            eprintln!(
                "usage: tasks docs [--no-sitl] | tasks console [--only TEXT] | tasks pack-docs | tasks bench [--gpu] | tasks tx15 CARD"
            );
            2
        }
    };
    std::process::exit(code);
}
