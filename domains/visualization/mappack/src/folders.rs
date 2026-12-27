//! Where the real places are kept: the folders each OS has for what a program downloads, so that a
//! read-only app and every checkout use the same ones.
//!
//! | | the packs (needed to fly, also with no network) | what they were made from |
//! | --- | --- | --- |
//! | macOS | `~/Library/Application Support/SIM001/maps` | `~/Library/Caches/SIM001/maps` |
//! | Linux | `$XDG_DATA_HOME/sim001/maps` (`~/.local/share`) | `$XDG_CACHE_HOME/sim001/maps` (`~/.cache`) |
//! | Windows | `%LOCALAPPDATA%\SIM001\maps` | `%LOCALAPPDATA%\SIM001\Cache\maps` |
//!
//! `SIM001_MAPS` puts both in a folder of its own (the tests do).

use std::path::PathBuf;

#[derive(Clone, Copy)]
enum Os {
    Mac,
    Windows,
    Linux,
}

struct Folders {
    packs: PathBuf,
    cache: PathBuf,
}

impl Folders {
    fn of(os: Os, env: &impl Fn(&str) -> Option<PathBuf>) -> Folders {
        if let Some(own) = env("SIM001_MAPS") {
            return Folders { cache: own.join("cache"), packs: own };
        }
        let home = env("HOME").unwrap_or_default();
        let (packs, cache) = match os {
            Os::Mac => (home.join("Library/Application Support/SIM001"), home.join("Library/Caches/SIM001")),
            Os::Windows => {
                let local = env("LOCALAPPDATA").unwrap_or(home).join("SIM001");
                (local.clone(), local.join("Cache"))
            }
            Os::Linux => (
                env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")).join("sim001"),
                env("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")).join("sim001"),
            ),
        };
        Folders { packs: packs.join("maps"), cache: cache.join("maps") }
    }

    fn here() -> Folders {
        let os = if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        };
        Folders::of(os, &|k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from))
    }
}

/// The pack of a real place.
pub fn pack_dir(name: &str) -> PathBuf {
    Folders::here().packs.join(name)
}

/// The console's map of a real place (the photo and the heights), in its pack.
pub fn console_dir(name: &str) -> PathBuf {
    pack_dir(name).join(crate::CONSOLE_DIR)
}

/// What the servers answered, for `mapbuild` to use again.
pub fn cache_dir() -> PathBuf {
    Folders::here().cache
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_os_has_its_own_folders() {
        let env = |k: &str| match k {
            "HOME" => Some(PathBuf::from("/h")),
            "LOCALAPPDATA" => Some(PathBuf::from("/l")),
            _ => None,
        };
        let f = |os| {
            let f = Folders::of(os, &env);
            (f.packs.display().to_string(), f.cache.display().to_string())
        };
        assert_eq!(
            f(Os::Mac),
            ("/h/Library/Application Support/SIM001/maps".into(), "/h/Library/Caches/SIM001/maps".into())
        );
        assert_eq!(f(Os::Linux), ("/h/.local/share/sim001/maps".into(), "/h/.cache/sim001/maps".into()));
        assert_eq!(f(Os::Windows), ("/l/SIM001/maps".into(), "/l/SIM001/Cache/maps".into()));
    }

    #[test]
    fn the_environment_moves_them() {
        let xdg = |k: &str| match k {
            "HOME" => Some(PathBuf::from("/h")),
            "XDG_DATA_HOME" => Some(PathBuf::from("/d")),
            "XDG_CACHE_HOME" => Some(PathBuf::from("/c")),
            _ => None,
        };
        let f = Folders::of(Os::Linux, &xdg);
        assert_eq!((f.packs, f.cache), ("/d/sim001/maps".into(), "/c/sim001/maps".into()));
        let own = |k: &str| (k == "SIM001_MAPS").then(|| PathBuf::from("/t"));
        let f = Folders::of(Os::Mac, &own);
        assert_eq!((f.packs, f.cache), ("/t".into(), "/t/cache".into()));
    }
}
