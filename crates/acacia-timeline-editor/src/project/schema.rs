//! What the strict runtime loader accepts of each track type, as data. The
//! Timeline panel's fields, the key commands and the default clip of a type
//! all read it, so a field the runtime does not read cannot be authored.

use acacia_editor::project::CurveValueKind;
use acacia_import::TIMELINE_ASSET_TYPE;

use super::descriptor::timeline_track_is_registered;

const EASES: &[&str] = &[
    "Linear",
    "InSine",
    "OutSine",
    "InOutSine",
    "InQuad",
    "OutQuad",
    "InOutQuad",
    "InCubic",
    "OutCubic",
    "InOutCubic",
    "InQuart",
    "OutQuart",
    "InOutQuart",
    "InExpo",
    "OutExpo",
    "InOutExpo",
    "InBack",
    "OutBack",
    "InOutBack",
    "InElastic",
    "OutElastic",
    "InOutElastic",
    "InBounce",
    "OutBounce",
    "InOutBounce",
    "Spring",
];
/// The curve modes that map a clip's time; an empty value, the key left out, is none.
const EXTRAPOLATIONS: &[&str] = &["", "Clamp", "Loop", "PingPong"];
const INTERPOLATIONS: &[&str] = &["Step", "Linear", "CubicSpline"];
const CONTROL_MODES: &[&str] = &["EnableEntity", "SpawnPrefab", "DriveNestedTimeline", "DriveTimeControl"];
const MARKER_TYPES: &[&str] = &["Signal"];

/// The track types the panel offers by name. A property track is named by its
/// class, which only the managed assembly knows, so it is typed in.
pub const BUILTIN_TRACK_TYPES: &[&str] = &[
    "Transform3DPosition",
    "Transform3DRotation",
    "Transform3DScale",
    "Transform2DPosition",
    "Transform2DRotation",
    "Transform2DScale",
    "AnimationOverride",
    "Activation",
    "Audio",
    "MethodCall",
    "Control",
    "NestedTimeline",
    "CameraCut",
    "CameraBlend",
    "Playable",
];

/// Retired built-in track type spellings that stay reserved and cannot be
/// registered or authored as custom tracks.
pub(super) const RETIRED_UI_PROPERTY_TRACK: &str = "UiProperty";

pub(super) fn is_retired_track_type(type_name: &str) -> bool {
    type_name == RETIRED_UI_PROPERTY_TRACK
}

pub(super) struct RetiredTrackSite<'a> {
    pub index: usize,
    pub id: Option<&'a str>,
    pub clips: Vec<(usize, Option<&'a str>)>,
}

pub(super) fn format_retired_track_diagnostic(asset_label: &str, tracks: &[RetiredTrackSite<'_>]) -> Option<String> {
    if tracks.is_empty() {
        return None;
    }
    let parts: Vec<String> = tracks
        .iter()
        .map(|track| {
            let track_index = track.index;
            if track.clips.is_empty() {
                let detail = match track.id {
                    Some(id) => format!("track '{id}' (tracks[{track_index}])"),
                    None => format!("tracks[{track_index}]"),
                };
                format!("{detail}: empty track; UiProperty tracks were removed. Animate the element in CSS.")
            } else {
                let clip_sites: Vec<String> = track
                    .clips
                    .iter()
                    .map(|(clip_index, clip_id)| {
                        let site = format!("tracks[{track_index}].clips[{clip_index}]");
                        match clip_id {
                            Some(id) => format!("clip '{id}' ({site})"),
                            None => site,
                        }
                    })
                    .collect();
                let joined = clip_sites.join(", ");
                let detail = match track.id {
                    Some(id) => format!("track '{id}', {joined}"),
                    None => joined,
                };
                format!("{detail}: UiProperty clips were removed. Animate the element in CSS.")
            }
        })
        .collect();
    Some(format!("{TIMELINE_ASSET_TYPE} {asset_label}: {}", parts.join("; ")))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum FieldKind {
    Text,
    /// A string the runtime requires but allows to be empty.
    AssetText,
    Time,
    Positive,
    Choice(&'static [&'static str]),
    Suggest(&'static [&'static str]),
    Flag,
    /// A binding slot of one kind.
    Slot(&'static str),
    /// A binding slot of the kind the clip's `mode` needs.
    ModeSlot,
    /// A binding slot of any kind, which must exist.
    AnySlot,
    /// `key=value; other=value`, stored as a string map.
    Payload,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct FieldRule {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    pub required: bool,
    /// What the runtime takes when the key is absent.
    pub absent: &'static str,
}

const fn required(key: &'static str, label: &'static str, kind: FieldKind) -> FieldRule {
    FieldRule {
        key,
        label,
        kind,
        required: true,
        absent: "",
    }
}

const fn optional(key: &'static str, label: &'static str, kind: FieldKind, absent: &'static str) -> FieldRule {
    FieldRule {
        key,
        label,
        kind,
        required: false,
        absent,
    }
}

pub(super) const TRACK_FIELDS: &[FieldRule] = &[
    required("name", "Name", FieldKind::Text),
    required("binding", "Binding", FieldKind::Slot("Entity")),
    optional("muted", "Muted", FieldKind::Flag, "false"),
    optional("locked", "Locked", FieldKind::Flag, "false"),
];
pub(super) const CLIP_START: FieldRule = required("start", "Start", FieldKind::Time);
pub(super) const CLIP_TIMING: &[FieldRule] = &[
    required("duration", "Length", FieldKind::Positive),
    optional("speed", "Speed", FieldKind::Positive, "1"),
    optional("blend_in", "Blend in", FieldKind::Time, "0"),
    optional("blend_out", "Blend out", FieldKind::Time, "0"),
    optional("blend_in_curve", "Blend in curve", FieldKind::Choice(EASES), "Linear"),
    optional("blend_out_curve", "Blend out curve", FieldKind::Choice(EASES), "Linear"),
];
pub(super) const CURVE_FIELDS: &[FieldRule] = &[
    optional(
        "interpolation",
        "Interpolation",
        FieldKind::Choice(INTERPOLATIONS),
        "Linear",
    ),
    optional(
        "pre_extrapolation",
        "Before clip",
        FieldKind::Choice(EXTRAPOLATIONS),
        "",
    ),
    optional(
        "post_extrapolation",
        "After clip",
        FieldKind::Choice(EXTRAPOLATIONS),
        "",
    ),
];
pub(super) const MARKER_FIELDS: &[FieldRule] = &[
    required("time", "Time", FieldKind::Time),
    required("type", "Type", FieldKind::Suggest(MARKER_TYPES)),
    optional("binding", "Binding", FieldKind::AnySlot, ""),
    optional("payload", "Payload", FieldKind::Payload, ""),
];

const CAMERA_RIG: FieldKind = FieldKind::Slot("CameraRig");
const TIME_CONTROL: FieldKind = FieldKind::Slot("TimeControl");

/// Which scene nodes a track can drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrackTarget {
    Nodes2D,
    Nodes3D,
    AnyNode,
}

/// One track type: what its track and its clips hold beyond the common fields.
#[derive(Clone, Copy, Debug)]
pub(super) struct TrackSchema {
    pub track: &'static [FieldRule],
    pub clip: &'static [FieldRule],
    /// Whether its clips hold keys.
    pub curve: bool,
    pub kind: Option<CurveValueKind>,
    /// A method call has no length: it happens at its start.
    pub timed: bool,
    pub target: TrackTarget,
}

const fn curve(kind: CurveValueKind, target: TrackTarget) -> TrackSchema {
    TrackSchema {
        track: &[],
        clip: &[],
        curve: true,
        kind: Some(kind),
        timed: true,
        target,
    }
}

const fn event(clip: &'static [FieldRule]) -> TrackSchema {
    TrackSchema {
        track: &[],
        clip,
        curve: false,
        kind: None,
        timed: true,
        target: TrackTarget::AnyNode,
    }
}

pub(super) fn track_schema(type_name: &str) -> TrackSchema {
    let schema = builtin_track_schema(type_name);
    // A registered track: its descriptor holds what its clips carry, in place of
    // any fields a built-in track of that name has.
    if timeline_track_is_registered(type_name) {
        return TrackSchema {
            clip: &[],
            curve: false,
            kind: None,
            ..schema
        };
    }
    schema
}

fn builtin_track_schema(type_name: &str) -> TrackSchema {
    use CurveValueKind::{Float, Vector};
    use TrackTarget::{AnyNode, Nodes2D, Nodes3D};
    match type_name {
        "Transform3DPosition" | "Transform3DScale" => curve(Vector(3), Nodes3D),
        "Transform3DRotation" => curve(Vector(4), Nodes3D),
        "Transform2DPosition" | "Transform2DScale" => curve(Vector(2), Nodes2D),
        "Transform2DRotation" => curve(Float, Nodes2D),
        "AnimationOverride" => TrackSchema {
            track: const { &[required("parameter", "Parameter", FieldKind::Text)] },
            ..curve(Float, AnyNode)
        },
        "Activation" => event(
            const {
                &[optional(
                    "active_when_in_clip",
                    "Active in clip",
                    FieldKind::Flag,
                    "true",
                )]
            },
        ),
        "Audio" => event(
            const {
                &[
                    required("sound", "Sound", FieldKind::AssetText),
                    optional("fade_out", "Fade out", FieldKind::Time, "0"),
                ]
            },
        ),
        "MethodCall" => TrackSchema {
            track: const {
                &[
                    required("component", "Component", FieldKind::Text),
                    required("method", "Method", FieldKind::Text),
                ]
            },
            timed: false,
            ..event(&[])
        },
        "Control" => event(
            const {
                &[
                    required("binding", "Target", FieldKind::ModeSlot),
                    required("mode", "Mode", FieldKind::Choice(CONTROL_MODES)),
                ]
            },
        ),
        "NestedTimeline" => event(const { &[required("binding", "Target", TIME_CONTROL)] }),
        "CameraCut" => event(const { &[required("camera", "Camera", CAMERA_RIG)] }),
        "CameraBlend" => event(
            const {
                &[
                    required("from_camera", "From", CAMERA_RIG),
                    required("to_camera", "To", CAMERA_RIG),
                    optional("blend_curve", "Curve", FieldKind::Choice(EASES), "Linear"),
                ]
            },
        ),
        "Playable" => event(const { &[required("binding", "Target", FieldKind::AnySlot)] }),
        // A property track: the class it names decides its value type, and
        // only the keys already there can tell the editor what that is.
        _ => TrackSchema {
            track: &[],
            clip: &[],
            curve: true,
            kind: None,
            timed: true,
            target: AnyNode,
        },
    }
}

/// The slot kind a control clip's mode targets.
pub(super) fn control_slot_kind(mode: &str) -> &'static str {
    match mode {
        "SpawnPrefab" => "Asset",
        "DriveNestedTimeline" | "DriveTimeControl" => "TimeControl",
        _ => "Entity",
    }
}
