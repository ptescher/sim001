//! Which version of the Alpine Valley is drawn: its season. The valley always has its ski village
//! and chairlift. Chosen once, before the world is built (`--scene NAME`); the terrain, the forest,
//! the buildings and the renderer all ask it.
//!
//! | Scene | Season |
//! | --- | --- |
//! | `valley` (the default) | summer |
//! | `winter` | winter (December, the village dressed for the holidays) |

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Season {
    #[default]
    Summer,
    /// Snow on the ground and on the spruce, bare aspens, a frozen lake, and a December afternoon:
    /// the sun behind the peaks, and the village lit up for the holidays.
    Winter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    pub season: Season,
}

impl Environment {
    /// The scenes by name: `valley` (summer) and `winter`.
    pub fn named(name: &str) -> Option<Environment> {
        match name {
            "valley" => Some(Environment::default()),
            "winter" => Some(Environment { season: Season::Winter }),
            _ => None,
        }
    }

    /// The scenes' names, for a usage line.
    pub const NAMES: [&'static str; 2] = ["valley", "winter"];
}

static ENVIRONMENT: OnceLock<Environment> = OnceLock::new();

/// Chooses the scene. Once, before the world is built; the default is the summer valley.
pub fn set_environment(e: Environment) -> Result<(), String> {
    ENVIRONMENT.set(e).map_err(|_| "the scene is already chosen".to_string())
}

/// The scene: the one chosen, or the summer valley.
pub fn environment() -> Environment {
    ENVIRONMENT.get().copied().unwrap_or_default()
}

pub fn winter() -> bool {
    environment().season == Season::Winter
}

/// Whether the place has the ski village: the Alpine Valley does, in every season (not a Towers
/// arena or a real place).
pub fn has_village() -> bool {
    crate::terrain::alpine()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_valley_has_its_village_in_summer_and_in_winter() {
        assert_eq!(Environment::NAMES, ["valley", "winter"]);
        assert_eq!(Environment::named("valley").map(|e| e.season), Some(Season::Summer));
        assert_eq!(Environment::named("winter").map(|e| e.season), Some(Season::Winter));
        assert_eq!(Environment::named("village"), None, "the village is no longer a scene of its own");
        assert_eq!(Environment::named("mars"), None);
        assert!(has_village(), "the Alpine Valley has its village, as it opens");
    }
}
