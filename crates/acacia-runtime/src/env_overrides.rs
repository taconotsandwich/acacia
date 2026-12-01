use std::{ffi::OsString, path::PathBuf};

/// User overrides a Player entry point reads from its environment once, before
/// boot starts, and hands to the runtime as values. Nothing below the entry
/// point reads these variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvOverrides {
    /// `ACACIA_DATA_DIR`: packed project data to use in place of the data
    /// discovered beside the executable, when that directory exists.
    pub data_dir: Option<PathBuf>,
    /// `ACACIA_INSPECT_LISTEN`: bind address for remote inspection (unset or empty = inert).
    pub inspect_listen: Option<String>,
    /// `ACACIA_INSPECT_TOKEN`: optional 64-char hex 256-bit bearer token override.
    pub inspect_token: Option<String>,
}

impl EnvOverrides {
    pub const DATA_DIR: &'static str = "ACACIA_DATA_DIR";
    pub const INSPECT_LISTEN: &'static str = "ACACIA_INSPECT_LISTEN";
    pub const INSPECT_TOKEN: &'static str = "ACACIA_INSPECT_TOKEN";

    /// Read the overrides through `get`, which entry points back with
    /// `std::env::var_os` and tests with a closure over fixed values.
    pub fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            data_dir: get(Self::DATA_DIR).map(PathBuf::from),
            inspect_listen: read_nonempty_string(get(Self::INSPECT_LISTEN)),
            inspect_token: read_nonempty_string(get(Self::INSPECT_TOKEN)),
        }
    }
}

fn read_nonempty_string(raw: Option<OsString>) -> Option<String> {
    let raw = raw?;
    let s = raw.to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
