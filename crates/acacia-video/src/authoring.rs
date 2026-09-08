//! What the video package adds to the authoring surface.
//!
//! This is data: the element and attributes an author may write once the
//! project selects the video package, and the runtime extension a mounted
//! document needs before those elements can play. The compiler merges this
//! fragment with the engine's own; a document that writes `<video>` without
//! the package selected does not compile.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment};

/// The owner key every video authoring entry is filed under.
pub const VIDEO_AUTHORING_OWNER: &str = "acacia-video";

/// The version of the video authoring schema.
pub const VIDEO_AUTHORING_SCHEMA_VERSION: u32 = 1;

/// The extension a runtime registers to mount video elements.
pub const VIDEO_RUNTIME_EXTENSION: &str = "acacia-video.ui";

/// The behavior suite that covers the video surface.
const VIDEO_SUITE: &str = "video_ui";

/// The attributes a `<video>` element accepts. This is also the set the
/// mounted extension may write: a package writes what it published.
pub(crate) const VIDEO_ATTRIBUTES: &[&str] = &[
    "autoplay",
    "loop",
    "playback-speed",
    "poster",
    "error-poster",
    "poster-when-stopped",
    "object-fit",
    "object-position",
];

/// The video package's authoring surface.
///
/// # Panics
///
/// Panics when a name here is not a valid descriptor key, which would mean an
/// entry could never be addressed by identity.
pub fn video_authoring_fragment() -> UiAuthoringFragment {
    let owner = DescriptorKey::new(VIDEO_AUTHORING_OWNER).expect("video owner key");
    let extension = DescriptorKey::new(VIDEO_RUNTIME_EXTENSION).expect("video extension key");
    let mut fragment = UiAuthoringFragment::new(owner, VIDEO_AUTHORING_SCHEMA_VERSION)
        .with_runtime_extension(extension)
        .package_entry(UiAuthoringEntryKind::Element, "video", VIDEO_SUITE)
        .expect("video is a descriptor name");
    for attribute in VIDEO_ATTRIBUTES {
        fragment = fragment
            .package_entry(UiAuthoringEntryKind::Attribute, *attribute, VIDEO_SUITE)
            .expect("video attribute names are descriptor names");
    }
    fragment
}

#[cfg(test)]
#[path = "tests/authoring/mod.rs"]
mod tests;
