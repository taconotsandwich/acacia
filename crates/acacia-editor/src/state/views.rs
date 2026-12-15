use super::InspectorField;

/// One editable field of a timeline track, clip or marker. `choices` is what the
/// panel's next-choice button walks; a field without any is typed.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineFieldView {
    pub key: String,
    pub label: String,
    pub value: String,
    pub choices: Vec<String>,
}

/// One key of a timeline clip's curve, at clip-local `time`.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineKeyView {
    pub time: f64,
    pub value: String,
}

/// One event marker on the timeline's ruler.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineMarkerView {
    pub id: String,
    pub type_name: String,
    pub time: f64,
    pub fields: Vec<TimelineFieldView>,
}

/// One track of the selected timeline, for the read-only Timeline panel. Mirrors
/// a `[[tracks]]` table in the timeline `.acaciadata` document.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineTrackView {
    pub id: String,
    pub name: String,
    /// The track's `type`: one of the bindgen-emitted built-in track types such
    /// as `Transform3DPosition`, or a registered one; empty when the document omits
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
    pub fields: Vec<TimelineFieldView>,
}

/// One clip on a timeline track, positioned on its lane by `[start, start +
/// duration]`. Mirrors a `clips` entry under a `[[tracks]]` table.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineClipView {
    pub id: String,
    pub track_id: String,
    pub start: f64,
    pub duration: f64,
    pub fields: Vec<TimelineFieldView>,
    /// In time order. Key times run from 0 at the clip's start at its `speed`.
    pub keys: Vec<TimelineKeyView>,
    /// Whether its clips hold keys at all.
    pub curve: bool,
    /// Whether the keys hold a value that can only step.
    pub discrete: bool,
    pub speed: f64,
    /// What a registered track's descriptor shows of this clip, keyed for the
    /// inspector. Empty on a track without a descriptor.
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
    pub is_tween: bool,
    /// Changes when a tween graph changes, invalidating its positional node ids.
    pub revision: String,
    /// Short context shown in the Timeline toolbar: "Timeline Asset" or
    /// "Timeline Instance".
    pub context_label: String,
    /// Status/details row for the current timeline context.
    pub status_label: String,
    /// Whether structural timeline authoring commands apply to this selection.
    pub editable: bool,
    /// Whether playback/scrub controls can drive a live bound instance. Asset-only
    /// timelines are editable but have no runtime bindings.
    pub playback_enabled: bool,
    /// The types a new track can be: the built-in tracks, then the registered.
    pub track_types: Vec<String>,
    pub duration: f32,
    pub tracks: Vec<TimelineTrackView>,
    pub clips: Vec<TimelineClipView>,
    pub markers: Vec<TimelineMarkerView>,
}

/// The time an open scrub preview shows its timeline at.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelinePreviewSnapshot {
    pub asset_id: String,
    pub time: f32,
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
    /// What keeps this key from playing, empty when nothing does.
    pub problem: String,
    /// The sprite asset a sprite clip frame resolves to, empty when it resolves
    /// to none.
    pub sprite_asset: String,
}

/// One editable/readable animation property lane. Sprite clips expose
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
    /// How the lane's curve runs between keys. Empty for a lane with no curve.
    pub interpolation: String,
    pub keys: Vec<AnimationKeyView>,
}

/// What the selected 3D clip's keys answer to, when that is not simply its own
/// document. See `project::animation::imported` for the policy.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipSourceView {
    pub status: String,
    pub action: ClipSourceAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipSourceAction {
    None,
    MakeEditableCopy,
    RefreshFromSource,
}

/// The selected animation context parsed for the Animation panel. `None` in
/// [`super::EditorState::snapshot`]; the session snapshot populates it from
/// selected `SpriteAnimationClip`/`AnimationClip3D` assets or from an explicit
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
    /// Exact `SpriteAnimationClip` traversal count as authored; empty for other
    /// clip types. `0` means indefinite playback.
    pub repeat_count: String,
    /// `AnimationClip3D` loop mode; empty for sprite clips.
    pub loop_mode: String,
    pub direction: String,
    pub lanes: Vec<AnimationLaneView>,
    /// Why the clip would not import or play as authored, most specific first.
    pub problems: Vec<String>,
}

/// The preview of the clip the Animation panel shows, evaluated by the runtime's
/// own animator. `None` in the snapshot unless a sprite clip is open in a showing
/// panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimationPreviewView {
    pub asset_id: String,
    /// Whether the clip's timing can play at all; `problem` says why not.
    pub playable: bool,
    pub playing: bool,
    pub speed: f32,
    /// The animator's playback time in seconds.
    pub time: f32,
    /// The frame the animator resolved.
    pub frame: Option<usize>,
    pub frame_label: String,
    /// The sprite asset that frame shows, empty when it resolves to none.
    pub frame_asset: String,
    pub total_label: String,
    pub problem: String,
}

/// One value a timeline produces at a scrub time. A transform variant is ready to
/// overlay onto a scene node: the bound node's complete local pose for that
/// component (the transform binders set, not add, the sampled value), in the same
/// local space the C# `Transform3D.Local*` binders write -- matching the on-disk
/// curve units the runtime applies.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineSampleValue {
    /// Local position `[x, y, z]` (a `Transform3DPosition` track).
    Position([f32; 3]),
    /// Local rotation quaternion `[x, y, z, w]` (a `Transform3DRotation` track).
    Rotation([f32; 4]),
    /// Local scale `[x, y, z]` (a `Transform3DScale` track).
    Scale([f32; 3]),
    /// Local 2D position `[x, y]` (a `Transform2DPosition` track).
    Position2D([f32; 2]),
    /// Local 2D rotation in radians (a `Transform2DRotation` track).
    Rotation2D(f32),
    /// Local 2D scale `[x, y]` (a `Transform2DScale` track).
    Scale2D([f32; 2]),
    /// Whether the node is enabled (an `Activation` track, or a `Control` track
    /// enabling an entity).
    Enabled(bool),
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
/// is empty. Produced by the timeline editor's
/// `project::sample_selected_timeline` and overlaid onto the editor's
/// preview scene non-destructively (the authoring state is never mutated).
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineSampleEdit {
    pub node: String,
    pub value: TimelineSampleValue,
}
