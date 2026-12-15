pub(crate) use acacia_build::platform::TargetPlatform;

use crate::install_error::InstallError;

pub(crate) trait BundleTargetPlatform: Sized {
    fn parse(value: &str) -> Result<Self, InstallError>;
    fn id(self) -> &'static str;
    fn is_linux(&self) -> bool;
    fn is_macos(&self) -> bool;
}

impl BundleTargetPlatform for TargetPlatform {
    fn parse(value: &str) -> Result<Self, InstallError> {
        match value.parse::<Self>() {
            Ok(target @ (Self::Fedora | Self::MacOS | Self::SteamOS | Self::Ubuntu)) => Ok(target),
            _ => Err(InstallError::UnknownTargetPlatform {
                value: value.to_owned(),
            }),
        }
    }

    fn id(self) -> &'static str {
        self.package_token()
    }

    fn is_linux(&self) -> bool {
        matches!(self, Self::Fedora | Self::SteamOS | Self::Ubuntu)
    }

    fn is_macos(&self) -> bool {
        *self == Self::MacOS
    }
}
