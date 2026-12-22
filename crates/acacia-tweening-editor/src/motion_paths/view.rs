use acacia_tween::TweenClip;

use crate::tween_preview::TweenPreviewBinding;

/// A clip that animates a 2D or 3D vector to a value: a key of a motion
/// path.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionKey {
    /// The name of the target the clip drives.
    pub binding: String,
    /// The Timeline track and clip labels of the clip, which a click on the
    /// key selects.
    pub track: String,
    pub clip: String,
    /// The clip's index in the tween document.
    pub node: usize,
    /// The value the clip animates to: 2 or 3 components.
    pub value: Vec<f32>,
}

/// The open tween as the viewport draws it, published in the snapshot: the
/// clip, how the session binds its targets in the scene, and its keys.
#[derive(Clone, Debug, PartialEq)]
pub struct TweenMotionView {
    pub asset_id: String,
    /// Changes with the tween's content, as the Timeline panel's revision.
    pub revision: String,
    /// The clip in its serialized form.
    pub clip: Vec<u8>,
    pub bindings: Vec<TweenPreviewBinding>,
    pub keys: Vec<MotionKey>,
}

impl TweenMotionView {
    /// The clip the view holds.
    pub fn clip(&self) -> Option<TweenClip> {
        acacia_tween::engine::clip_deserialize(&self.clip).ok()
    }
}
