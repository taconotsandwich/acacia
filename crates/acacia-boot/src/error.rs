use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

#[derive(Debug)]
pub enum BootError {
    Image(acacia_loader::ContentImageError),
    Manifest(acacia_loader::AssetError),
    Settings(String),
    Scripts(String),
    Node(acacia_node::NodeError),
    StartupNodeMissing(String),
    SettingMissing(String),
}

impl fmt::Display for BootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Image(error) => write!(f, "content image error: {error}"),
            Self::Manifest(error) => write!(f, "runtime manifest error: {error}"),
            Self::Settings(error) => write!(f, "settings error: {error}"),
            Self::Scripts(error) => write!(f, "script wiring error: {error}"),
            Self::Node(error) => write!(f, "startup node error: {error}"),
            Self::StartupNodeMissing(path) => {
                write!(f, "startup node payload is missing from the image: {path}")
            }
            Self::SettingMissing(path) => {
                write!(f, "settings payload is missing from the image: {path}")
            }
        }
    }
}

impl core::error::Error for BootError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Image(error) => Some(error),
            Self::Manifest(error) => Some(error),
            Self::Node(error) => Some(error),
            Self::Settings(_) | Self::Scripts(_) | Self::StartupNodeMissing(_) | Self::SettingMissing(_) => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TickError {
    AttachFailures(Vec<String>),
    Exited(i32),
}

impl fmt::Display for TickError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AttachFailures(failures) => {
                write!(f, "{} script attachment failure(s)", failures.len())?;
                for failure in failures {
                    write!(f, "; {failure}")?;
                }
                Ok(())
            }
            Self::Exited(code) => write!(f, "host already exited with code {code}"),
        }
    }
}

impl core::error::Error for TickError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShutdownError(pub acacia_app::ShutdownFailure);

impl fmt::Display for ShutdownError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "host shutdown failed: {}", self.0)
    }
}

impl core::error::Error for ShutdownError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.0)
    }
}

#[derive(Debug)]
pub enum RunError {
    Boot(BootError),
    Tick(TickError),
    Shutdown(ShutdownError),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Boot(error) => error.fmt(f),
            Self::Tick(error) => error.fmt(f),
            Self::Shutdown(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for RunError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Boot(error) => Some(error),
            Self::Tick(error) => Some(error),
            Self::Shutdown(error) => Some(error),
        }
    }
}

impl From<BootError> for RunError {
    fn from(error: BootError) -> Self {
        Self::Boot(error)
    }
}

impl From<TickError> for RunError {
    fn from(error: TickError) -> Self {
        Self::Tick(error)
    }
}

impl From<ShutdownError> for RunError {
    fn from(error: ShutdownError) -> Self {
        Self::Shutdown(error)
    }
}
