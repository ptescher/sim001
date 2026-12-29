//! A picture of each place, from the air: the launcher shows it on its PLACE step, and the loading
//! screen fills with it while the place is made. The procedural places' pictures are built in
//! (`places/`); a real place has its own beside its config, `maps/<name>/preview.jpg`, so a new
//! place needs no code. `places/capture.sh` takes them all.

use crate::{environment, terrain};
use std::borrow::Cow;
use std::path::Path;

/// The Alpine Valley in summer (JPEG, as they all are).
pub const VALLEY: &[u8] = include_bytes!("../places/valley.jpg");
/// The Alpine Valley in winter.
pub const WINTER: &[u8] = include_bytes!("../places/winter.jpg");
/// The Alpine Valley's clubhouse, from inside.
pub const CLUBHOUSE: &[u8] = include_bytes!("../places/clubhouse.jpg");
/// The valley of Towers.
pub const TOWERS: &[u8] = include_bytes!("../places/towers.jpg");

/// A real place's picture, from its folder in `maps/`; none if it has not been taken.
pub fn of_map(map_dir: &Path) -> Option<Vec<u8>> {
    std::fs::read(map_dir.join("preview.jpg")).ok()
}

/// The picture of the place being flown.
pub fn of_site() -> Option<Cow<'static, [u8]>> {
    if terrain::arena().is_some() {
        return Some(TOWERS.into());
    }
    if terrain::real().is_some() {
        return terrain::map_dir().and_then(of_map).map(Cow::from);
    }
    let here = environment::environment();
    Some(
        if here.indoors {
            CLUBHOUSE
        } else if environment::winter() {
            WINTER
        } else {
            VALLEY
        }
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_has_a_wide_picture() {
        let maps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../maps");
        let mut all = vec![("valley", VALLEY.to_vec()), ("winter", WINTER.to_vec()), ("towers", TOWERS.to_vec())];
        all.push(("clubhouse", CLUBHOUSE.to_vec()));
        for name in ["cypress", "berkeley"] {
            all.push((name, of_map(&maps.join(name)).unwrap_or_else(|| panic!("{name} has no preview.jpg"))));
        }
        for (name, jpeg) in all {
            let p = image::load_from_memory(&jpeg).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(p.width() * 9, p.height() * 16, "{name} is 16:9");
        }
        assert!(of_map(&maps.join("nowhere")).is_none());
    }

    #[test]
    fn the_site_as_it_opens_is_the_summer_valley() {
        assert_eq!(of_site().as_deref(), Some(VALLEY));
    }
}
