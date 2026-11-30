//! Which version of the Alpine Valley is drawn: its season, and whether people have built a village
//! in it. Chosen once, before the world is built (`--scene NAME`); the terrain, the forest, the
//! buildings and the renderer all ask it.
//!
//! | Scene | Season | Village |
//! | --- | --- | --- |
//! | `valley` (the default) | summer | no |
//! | `village` | summer | yes |
//! | `winter` | winter (December, the village dressed for the holidays) | yes |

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
    /// A small ski town on the valley floor, with a lift up the slope behind it (`village`).
    pub village: bool,
}

impl Environment {
    /// The scenes by name: `valley`, `village` and `winter`.
    pub fn named(name: &str) -> Option<Environment> {
        match name {
            "valley" => Some(Environment::default()),
            "village" => Some(Environment { season: Season::Summer, village: true }),
            "winter" => Some(Environment { season: Season::Winter, village: true }),
            _ => None,
        }
    }

    /// The scenes' names, for a usage line.
    pub const NAMES: [&'static str; 3] = ["valley", "village", "winter"];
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

/// Whether the valley has its village (only the procedural valley: not a Towers arena or a real
/// place).
pub fn has_village() -> bool {
    environment().village && crate::terrain::alpine()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scenes_are_the_valley_the_village_and_the_village_in_winter() {
        assert_eq!(Environment::named("valley"), Some(Environment::default()));
        assert_eq!(Environment::named("village").map(|e| (e.season, e.village)), Some((Season::Summer, true)));
        assert_eq!(Environment::named("winter").map(|e| (e.season, e.village)), Some((Season::Winter, true)));
        assert_eq!(Environment::named("mars"), None);
        for n in Environment::NAMES {
            assert!(Environment::named(n).is_some());
        }
    }
}
