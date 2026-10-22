/// The identity of a declared build profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BuildProfileId<'a>(pub &'a str);

impl BuildProfileId<'_> {
    pub const EMPTY: Self = Self("");

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl core::fmt::Display for BuildProfileId<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(self.0)
    }
}

/// A player build target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildTarget {
    Windows,
    MacOS,
    Linux,
    SteamOS,
    Fedora,
    Ubuntu,
    Web,
    Ios,
    Android,
    IosSimulator,
    Bare,
}

/// The compilation configuration of a player build.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildConfiguration {
    Debug,
    Release,
}

/// The data passed to a build preprocessor, the twin of the managed profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BuildProfile<'a> {
    pub id: BuildProfileId<'a>,
    pub name: &'a str,
    pub target: BuildTarget,
    pub configuration: BuildConfiguration,
    pub output_path: &'a str,
    pub startup_node_asset: &'a str,
    pub development: bool,
    pub aot: Option<bool>,
}
