#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TargetPlatform {
    Fedora,
    MacOS,
    SteamOS,
    Ubuntu,
}

impl TargetPlatform {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "fedora" => Ok(Self::Fedora),
            "macos" => Ok(Self::MacOS),
            "steamos" => Ok(Self::SteamOS),
            "ubuntu" => Ok(Self::Ubuntu),
            other => Err(format!(
                "unknown target platform '{other}'; expected fedora, steamos, ubuntu, or macos"
            )),
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Fedora => "fedora",
            Self::MacOS => "macos",
            Self::SteamOS => "steamos",
            Self::Ubuntu => "ubuntu",
        }
    }

    pub(crate) fn is_linux(self) -> bool {
        matches!(self, Self::Fedora | Self::SteamOS | Self::Ubuntu)
    }

    pub(crate) fn is_macos(self) -> bool {
        self == Self::MacOS
    }
}
