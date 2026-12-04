//! Gamepads for the sim and the cockpit: Apple's GameController on macOS, plus a raw-HID reader
//! for the Switch Pro Controller. `input::InputPlugin` fills `GcPads` each frame and
//! reads the pilot's input on top of it (keys, gamepad, radio, `controls.cfg`), the same in the sim and the cockpit.

pub mod gc_pad;
pub mod input;
#[cfg(target_os = "macos")]
mod switch_hid;

pub use gc_pad::{GcPads, PadSnapshot};
