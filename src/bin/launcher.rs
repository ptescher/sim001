//! `sim001_launcher`, the root's own program: `cargo run --release` from the root. It sets up your
//! controllers, opens the docs and starts the sim or the whole station; it is
//! `teleoperation_launcher` (domains/teleoperation/launcher). The sim is `cargo run --release --bin sim001`.

fn main() {
    teleoperation_launcher::main();
}
