//! The crate's one integration test binary.

#[cfg(all(feature = "build", feature = "acacia-rendering"))]
mod audio_project;
#[cfg(all(feature = "build", feature = "acacia-rendering"))]
mod managed_editor_project;
#[cfg(feature = "build")]
mod managed_player_project;
#[cfg(feature = "build")]
mod managed_project;
#[cfg(all(feature = "build", feature = "acacia-rendering"))]
mod managed_web_project;
#[cfg(feature = "build")]
mod native_project;
#[cfg(feature = "build")]
mod player_project;
mod support;
#[cfg(all(feature = "build", feature = "acacia-rendering"))]
mod video_project;
