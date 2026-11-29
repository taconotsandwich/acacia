//! The acacia-tilemap package's editor. It adds 2D tilemaps to the World
//! View, registering with the editor's host rather than the host knowing
//! tilemaps.

#![forbid(unsafe_code)]

#[cfg(feature = "world-view")]
mod world_view;
