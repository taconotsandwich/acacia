//! A game this editor did not start, reached over its live-update service. What
//! is changed on it plays at once and reaches the project only when saved, so
//! what is kept in between is named by what outlives a run of the game.

mod authored;
mod changes;
mod controls;
mod error;
mod mapping;
mod save;
mod session;
mod window;

pub use authored::authored;
pub use changes::{RemoteChange, Standing, parse_rows};
pub use controls::{Control, controls, gain_db};
pub use error::RemoteMixError;
pub use mapping::{EventAssetLookup, Mapped, RemoteHome, RemoteTarget, RemoteValue, map_edit};
pub use session::{RemoteSession, Texts};
pub use window::AudioRemoteWindow;

#[cfg(test)]
#[path = "../tests/remote.rs"]
mod tests;
