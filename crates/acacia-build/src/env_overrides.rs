use std::ffi::OsString;

/// The user overrides a build entry point reads from its environment once
/// and passes to the build as values, so the build library never reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvOverrides {
    /// The identity macOS bundles are signed with. `None` or a blank value
    /// signs with the first keychain identity, or ad hoc when there is none.
    pub codesign_identity: Option<String>,
    /// The notarytool keychain profile for a packaged macOS application.
    pub notarize_profile: Option<String>,
    /// Opt-in benchmark frame-timing feature (`acacia-runtime/frame-timing`).
    /// Off in every shipped build; enabled only when `ACACIA_BUILD_FRAME_TIMING=1`.
    pub frame_timing: bool,
}

impl EnvOverrides {
    pub const CODESIGN_IDENTITY: &'static str = "ACACIA_CODESIGN_IDENTITY";
    pub const NOTARIZE_PROFILE: &'static str = "ACACIA_NOTARIZE_PROFILE";
    pub const FRAME_TIMING: &'static str = "ACACIA_BUILD_FRAME_TIMING";

    /// Read the overrides through `get`: `std::env::var_os` at a binary entry
    /// point, a closure in tests. A value that is not UTF-8 counts as unset.
    pub fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            codesign_identity: get(Self::CODESIGN_IDENTITY).and_then(|value| value.into_string().ok()),
            notarize_profile: get(Self::NOTARIZE_PROFILE).and_then(|value| value.into_string().ok()),
            frame_timing: get(Self::FRAME_TIMING)
                .and_then(|value| value.into_string().ok())
                .is_some_and(|value| value.trim() == "1"),
        }
    }
}

#[cfg(test)]
#[path = "tests/env_overrides.rs"]
mod tests;
