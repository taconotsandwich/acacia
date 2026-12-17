use std::fmt;

#[cfg(all(feature = "player", not(target_arch = "wasm32")))]
mod player;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub mod web;
#[cfg(all(feature = "player", not(target_arch = "wasm32")))]
pub use player::{PackagedPlayerError, run_packaged_player, run_packaged_player_tcp};
pub mod evidence;
#[cfg(feature = "input")]
pub mod input;
#[cfg(feature = "rendering")]
pub mod rendering;
#[cfg(feature = "application")]
pub mod runtime_host;
#[cfg(feature = "ui")]
pub mod ui;
#[cfg(all(feature = "window", any(feature = "application", feature = "input")))]
mod windows;
pub mod worker;

pub mod managed;
pub use managed::ManagedTestError;
pub use managed::discover as discover_managed;
pub use managed::parse_discovery as parse_managed_discovery;
mod session;
pub use session::{TestSession, shutdown};

pub type CaptureFuture<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<image::RgbaImage, acacia_test::TestFailure>> + 'a>>;

#[derive(Debug)]
pub enum HostError {
    NotActive,
    ClockNotInstalled,
    NoManagedRuntime,
    Step(acacia_app::TickPanic),
    Shutdown(acacia_app::ShutdownError),
    ManagedDispatch(Box<dyn std::error::Error + Send + Sync>),
    Backend(Box<dyn std::error::Error + Send + Sync>),
}

impl HostError {
    pub fn managed_dispatch(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::ManagedDispatch(Box::new(error))
    }

    pub fn backend(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Backend(Box::new(error))
    }
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotActive => f.write_str("test host is not active"),
            Self::ClockNotInstalled => f.write_str("application test clock is not installed"),
            Self::NoManagedRuntime => f.write_str("application has no managed script runtime"),
            Self::Step(source) => fmt::Display::fmt(source, f),
            Self::Shutdown(source) => fmt::Display::fmt(source, f),
            Self::ManagedDispatch(source) => fmt::Display::fmt(source, f),
            Self::Backend(source) => fmt::Display::fmt(source, f),
        }
    }
}

impl std::error::Error for HostError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Step(source) => Some(source),
            Self::Shutdown(source) => Some(source),
            Self::ManagedDispatch(source) => Some(source.as_ref()),
            Self::Backend(source) => Some(source.as_ref()),
            Self::NotActive | Self::ClockNotInstalled | Self::NoManagedRuntime => None,
        }
    }
}

impl From<acacia_app::TickPanic> for HostError {
    fn from(source: acacia_app::TickPanic) -> Self {
        Self::Step(source)
    }
}

impl From<acacia_app::ShutdownError> for HostError {
    fn from(source: acacia_app::ShutdownError) -> Self {
        Self::Shutdown(source)
    }
}

pub trait Host {
    fn capture_frame(&mut self) -> CaptureFuture<'_>;
    fn execute_ui(
        &mut self,
        aliases: &std::collections::BTreeMap<String, acacia_script_host::reference::NodeRef>,
        target: &acacia_test::UITestTarget,
        action: acacia_test::UITestAction,
    ) -> Result<(), acacia_test::TestFailure>;
    fn step(&mut self) -> Result<(), HostError>;
    fn clock(&self) -> (u64, u64);
    fn shutdown(&mut self) -> Result<(), HostError>;
    fn is_active(&self) -> bool;
    fn capture_logs(&mut self);
    fn queue_input(&mut self, command: &acacia_test::TestCommand) -> Result<(), acacia_test::TestFailure>;
    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, HostError>;
}
