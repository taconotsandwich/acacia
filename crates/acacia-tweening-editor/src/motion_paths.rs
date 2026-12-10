//! Tween motion paths: what the viewport draws for the open tween (the
//! path each position track follows, its keys and the playhead) and the
//! selections and key edits a click or drag there makes on the tween.

use acacia_editor::package::ViewportGestureProvider;

pub mod gesture;
#[cfg(feature = "host")]
pub mod sampling;
mod view;
#[cfg(feature = "host")]
pub mod world_view;

pub use view::{MotionKey, TweenMotionView};

#[cfg(test)]
#[path = "tests/motion_paths/fixture.rs"]
mod fixture;

pub(crate) const PACKAGE: &str = "acacia-tweening";

const TWEEN_GESTURES: ViewportGestureProvider = ViewportGestureProvider {
    package: PACKAGE,
    apply: gesture::apply,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TWEEN_GESTURES);
    #[cfg(feature = "host")]
    world_view::register(registry);
}
