use super::InspectorField;

/// One track of the selected timeline, for the read-only Timeline panel. Mirrors
/// a `[[tracks]]` table in the timeline `.acaciadata` document.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineTrackView {
    pub id: String,
    pub name: String,
    /// The track's `type`: one of the bindgen-emitted built-in track types such
    /// as `TransformPosition`, or a registered one; empty when the document omits
    /// it.
    pub type_name: String,
    /// The authored timeline binding slot this track targets. Empty means the
    /// track is intentionally unbound and cannot drive runtime preview/playback
    /// until a binding is authored.
    pub binding: String,
    /// Human-readable binding state for the Timeline gutter, e.g. "Bound: Hero"
    /// or "Unbound". This keeps the panel honest about whether a lane can drive
    /// an object instead of hiding that behind the track type label.
    pub binding_label: String,
    pub muted: bool,
    pub locked: bool,
    pub clip_count: usize,
}

/// One clip on a timeline track, positioned on its lane by `[start, start +
/// duration]`. Mirrors a `clips` entry under a `[[tracks]]` table.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineClipView {
    pub id: String,
    pub track_id: String,
    pub start: f64,
    pub duration: f64,
    /// What a registered track's descriptor shows of this clip, keyed for the
    /// inspector. Empty on a transform track.
    pub payload: Vec<InspectorField>,
}

/// The selected timeline context parsed for the Timeline panel. `None` in
/// [`super::EditorState::snapshot`] (the state holds no project dir to read
/// source files); [`crate::session::EditorSession::snapshot`] populates it from
/// the active asset selection when that asset is a timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelinePanelView {
    pub asset_id: String,
    pub asset_name: String,
    /// Short context shown in the Timeline toolbar: "Timeline Asset" or
    /// "Timeline Instance".
    pub context_label: String,
    /// Status/details row for the current timeline context.
    pub status_label: String,
    /// Whether structural timeline authoring commands apply to this selection.
    pub editable: bool,
    /// Whether playback/scrub controls can drive a live bound instance or preview
    /// a registered track. A timeline asset of transform tracks alone is editable
    /// but has no runtime bindings.
    pub playback_enabled: bool,
    /// The types a new track can be: the transform tracks, then the registered.
    pub track_types: Vec<String>,
    pub duration: f32,
    pub tracks: Vec<TimelineTrackView>,
    pub clips: Vec<TimelineClipView>,
}

/// One key in an animation lane. Time values are seconds in the selected clip.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationKeyView {
    pub index: usize,
    pub lane_index: usize,
    pub label: String,
    pub value: String,
    pub source: String,
    pub time: f32,
    pub duration: f32,
}

/// One editable/readable animation property lane. 2D sprite clips expose
/// `SpriteRenderer/Sprite`; 3D clips expose authored bone, morph, and
/// root-motion curve lanes when those curves exist in the clip source.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationLaneView {
    pub index: usize,
    pub id: String,
    pub group: String,
    pub name: String,
    pub value_kind: String,
    pub summary: String,
    pub keys: Vec<AnimationKeyView>,
}

/// The selected animation context parsed for the Animation panel. `None` in
/// [`super::EditorState::snapshot`]; the session snapshot populates it from
/// selected `AnimationClip2D`/`AnimationClip3D` assets or from an explicit
/// animator component binding on the selected world node.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationPanelView {
    pub asset_id: String,
    pub asset_name: String,
    pub context_label: String,
    pub status_label: String,
    pub clip_kind: String,
    pub editable: bool,
    pub duration: f32,
    pub frame_duration: f32,
    pub sample_rate: f32,
    /// Exact `AnimationClip2D` traversal count as authored; empty for other
    /// clip types. `0` means indefinite playback.
    pub repeat_count: String,
    /// `AnimationClip3D` loop mode; empty for 2D clips.
    pub loop_mode: String,
    pub direction: String,
    pub lanes: Vec<AnimationLaneView>,
}

/// One value a timeline produces at a scrub time. A transform variant is ready to
/// overlay onto a scene node: the bound node's complete local pose for that
/// component (the transform binders set, not add, the sampled value), in the same
/// local space the C# `Transform3D.Local*` binders write -- matching the on-disk
/// curve units the runtime applies.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineSampleValue {
    /// Local position `[x, y, z]` (a `TransformPosition` track).
    Position([f32; 3]),
    /// Local rotation quaternion `[x, y, z, w]` (a `TransformRotation` track).
    Rotation([f32; 4]),
    /// Local scale `[x, y, z]` (a `TransformScale` track).
    Scale([f32; 3]),
    /// What a registered track's descriptor reported for its clip under the
    /// playhead. It moves no transform.
    Track {
        type_name: String,
        track: String,
        clip: String,
        local_time: f32,
        value: String,
    },
}

/// A single timeline-sampled edit: the value a track contributes to its bound
/// node at a scrub time. `node` is the binding slot id, which the editor encodes
/// as the target scene node's name; a registered track may have none, and then it
/// is empty. Produced by
/// `crate::project::sample_selected_timeline` and overlaid onto the editor's
/// preview scene non-destructively (the authoring state is never mutated).
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineSampleEdit {
    pub node: String,
    pub value: TimelineSampleValue,
}
