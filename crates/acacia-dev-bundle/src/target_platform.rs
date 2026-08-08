#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TargetPlatform {
    Fedora,
    MacOs,
    SteamOs,
    Ubuntu,
}

impl TargetPlatform {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "fedora" => Ok(Self::Fedora),
            "macos" => Ok(Self::MacOs),
            "steamos" => Ok(Self::SteamOs),
            "ubuntu" => Ok(Self::Ubuntu),
            other => Err(format!(
                "unknown target platform '{other}'; expected fedora, steamos, ubuntu, or macos"
            )),
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Fedora => "fedora",
            Self::MacOs => "macos",
            Self::SteamOs => "steamos",
            Self::Ubuntu => "ubuntu",
        }
    }

    pub(crate) fn is_linux(self) -> bool {
        matches!(self, Self::Fedora | Self::SteamOs | Self::Ubuntu)
    }

    pub(crate) fn is_macos(self) -> bool {
        self == Self::MacOs
    }
}
