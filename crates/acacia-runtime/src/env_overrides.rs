use std::{ffi::OsString, path::PathBuf};

/// User overrides a Player entry point reads from its environment once, before
/// boot starts, and hands to the runtime as values. Nothing below the entry
/// point reads these variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvOverrides {
    /// `ACACIA_DATA_DIR`: packed project data to use in place of the data
    /// discovered beside the executable, when that directory exists.
    pub data_dir: Option<PathBuf>,
}

impl EnvOverrides {
    pub const DATA_DIR: &'static str = "ACACIA_DATA_DIR";

    /// Read the overrides through `get`, which entry points back with
    /// `std::env::var_os` and tests with a closure over fixed values.
    pub fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            data_dir: get(Self::DATA_DIR).map(PathBuf::from),
        }
    }
}
