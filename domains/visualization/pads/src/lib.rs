//! Gamepads for the sim and the cockpit: Apple's GameController on macOS, plus a raw-HID reader
//! for the Switch Pro Controller. One `PadsPlugin` fills `GcPads` each frame.

pub mod gc_pad;
#[cfg(target_os = "macos")]
mod switch_hid;

use bevy::prelude::*;

pub use gc_pad::{GcPads, PadSnapshot};

/// Reads the gamepad each frame into `GcPads` (macOS; elsewhere it stays empty).
pub struct PadsPlugin {
    pub debug: bool,
}

impl Plugin for PadsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GcPads::new(self.debug))
            .add_systems(PreUpdate, (gc_pad::activate_app, gc_pad::poll).chain())
            .add_systems(Update, gc_pad::log_focus);
    }
}
