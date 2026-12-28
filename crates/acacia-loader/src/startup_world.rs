//! The one rule from a world's source file to the file a build packs it to.
//! The build writes both into the [`RuntimeManifest`](crate::RuntimeManifest),
//! and a player told to start in another world derives them again.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const SOURCE_EXTENSION: &str = ".acacia";
const PACKED_EXTENSION: &str = ".bin";

/// Why a path names no world a build could pack.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartupWorldError {
    #[error("the path is empty; name a .acacia file under assets/")]
    EmptyPath,
    #[error("'{path}' must be relative to the project")]
    AbsolutePath { path: String },
    #[error("'{path}' must name a .acacia file")]
    NotAcaciaFile { path: String },
    #[error("'{path}' must stay inside the project")]
    OutsideProject { path: String },
    #[error("'{path}' must be under assets/")]
    OutsideAssets { path: String },
}

/// The source file of a world and the file a build packs it to.
///
/// `/` and `\` both separate folders on every platform, so a project reads the
/// same wherever it is built or played, and neither path can leave the
/// directory it is joined onto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupWorldPaths {
    source: String,
    packed: String,
}

impl StartupWorldPaths {
    /// The paths of the world at `path`, which is relative to the project, as
    /// `startup_world` in `<name>.acaprj` is.
    pub fn new(path: &str) -> Result<Self, StartupWorldError> {
        if path.is_empty() {
            return Err(StartupWorldError::EmptyPath);
        }
        if path.starts_with(['/', '\\']) || starts_with_drive(path) {
            return Err(StartupWorldError::AbsolutePath { path: path.to_owned() });
        }
        let folders_and_file: Vec<&str> = path
            .split(['/', '\\'])
            .filter(|segment| !matches!(*segment, "" | "."))
            .collect();
        let source = folders_and_file.join("/");
        let Some(stem) = source
            .strip_suffix(SOURCE_EXTENSION)
            .filter(|stem| !stem.is_empty() && !stem.ends_with('/'))
        else {
            return Err(StartupWorldError::NotAcaciaFile { path: path.to_owned() });
        };
        if folders_and_file.contains(&"..") {
            return Err(StartupWorldError::OutsideProject { path: path.to_owned() });
        }
        let Some(world) = stem.strip_prefix("assets/") else {
            return Err(StartupWorldError::OutsideAssets { path: path.to_owned() });
        };
        // Windows joins `C:/world.bin` onto a directory as a path of its own.
        if starts_with_drive(world) {
            return Err(StartupWorldError::OutsideProject { path: path.to_owned() });
        }
        let packed = format!("{world}{PACKED_EXTENSION}");
        Ok(Self { source, packed })
    }

    /// The source file, relative to the project: `assets/worlds/arena.acacia`.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The packed file, relative to the data directory: `worlds/arena.bin`.
    pub fn packed(&self) -> &str {
        &self.packed
    }
}

fn starts_with_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
}

#[cfg(test)]
#[path = "tests/startup_world.rs"]
mod tests;
