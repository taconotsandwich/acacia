use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

#[derive(Debug, thiserror::Error)]
pub enum BootError {
    #[error("content image error: {0}")]
    Image(#[source] acacia_loader::ContentImageError),
    #[error("runtime manifest error: {0}")]
    Manifest(#[source] acacia_loader::AssetError),
    #[error("settings error: {0}")]
    Settings(String),
    #[error("script wiring error: {0}")]
    Scripts(String),
    #[error("startup node error: {0}")]
    Node(#[source] acacia_node::NodeError),
    #[error("startup node payload is missing from the image: {0}")]
    StartupNodeMissing(String),
    #[error("settings payload is missing from the image: {0}")]
    SettingMissing(String),
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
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

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("{0}")]
    Boot(#[from] BootError),
    #[error("{0}")]
    Tick(#[from] TickError),
    #[error("host shutdown failed: {0}")]
    Shutdown(#[from] acacia_app::ShutdownError),
}
