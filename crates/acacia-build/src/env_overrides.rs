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
}

impl EnvOverrides {
    pub const CODESIGN_IDENTITY: &'static str = "ACACIA_CODESIGN_IDENTITY";
    pub const NOTARIZE_PROFILE: &'static str = "ACACIA_NOTARIZE_PROFILE";

    /// Read the overrides through `get`: `std::env::var_os` at a binary entry
    /// point, a closure in tests. A value that is not UTF-8 counts as unset.
    pub fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            codesign_identity: get(Self::CODESIGN_IDENTITY)
                .and_then(|value| value.into_string().ok()),
            notarize_profile: get(Self::NOTARIZE_PROFILE)
                .and_then(|value| value.into_string().ok()),
        }
    }
}

#[cfg(test)]
#[path = "tests/env_overrides.rs"]
mod tests;
