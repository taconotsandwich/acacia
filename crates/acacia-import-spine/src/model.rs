//! Intermediate representation produced by the Spine 4.2 `.json` and `.skel`
//! parsers before conversion into Acacia 2D skeletal assets.

use acacia_animation2d::skeleton::{BoneInheritMode, PathPositionMode, PathRotateMode, PathSpacingMode, SlotBlendMode};
use acacia_animation2d::tracks::{PhysicsChannel2D, SequenceMode2D};

/// Structured failure returned by the Spine 4.2 `.json` or `.skel` parsers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpineFormatError {
    #[error("JSON parse failure: {detail}")]
    JsonSyntax { detail: String },
    #[error("unexpected end of .skel stream while reading {context}")]
    UnexpectedEof { context: &'static str },
    #[error("invalid varint encoding while reading {context}")]
    VarintOverflow { context: &'static str },
    #[error("invalid UTF-8 string in .skel while reading {context}")]
    InvalidUtf8 { context: &'static str },
    #[error("trailing unread bytes in .skel stream ({remaining} bytes remaining)")]
    TrailingBytes { remaining: usize },
    #[error("unsupported Spine version '{version}'; expected 4.2.x")]
    UnsupportedVersion { version: String },
    #[error("Spine .skel binary section '{feature}' is unverified; export as .spine-json")]
    UnverifiedBinaryFeature { feature: &'static str },
    #[error("{kind} count {count} exceeds safety cap {limit}")]
    CountLimitExceeded {
        kind: &'static str,
        count: usize,
        limit: usize,
    },
    #[error("invalid {kind} index {index} (count {count})")]
    InvalidIndex {
        kind: &'static str,
        index: usize,
        count: usize,
    },
    #[error("unknown {kind} reference '{name}'")]
    UnknownReference { kind: &'static str, name: String },
    #[error("unknown {section} timeline kind '{kind}'")]
    UnknownTimelineKind { section: &'static str, kind: String },
    #[error("invalid {kind} discriminant {value}")]
    InvalidDiscriminant { kind: &'static str, value: u32 },
    #[error("invalid hex color '{value}' for {field}")]
    InvalidHexColor { field: &'static str, value: String },
    #[error("invalid geometry in {context}: {detail}")]
    InvalidGeometry { context: &'static str, detail: String },
    #[error("invalid curve specification in {context}: {detail}")]
    InvalidCurve { context: &'static str, detail: String },
    #[error("non-finite numeric value in {context}")]
    NonFiniteNumber { context: &'static str },
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct SpineHeader {
    pub hash: String,
    pub spine_version: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub reference_scale: f32,
    pub fps: f32,
    pub images: String,
    pub audio: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineBone {
    pub name: String,
    pub parent: Option<usize>,
    pub length: f32,
    pub x: f32,
    pub y: f32,
    /// Setup rotation in degrees.
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    /// Setup X shear in degrees.
    pub shear_x: f32,
    /// Setup Y shear in degrees.
    pub shear_y: f32,
    pub inherit: BoneInheritMode,
    pub skin_required: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineSlot {
    pub name: String,
    pub bone: usize,
    pub color: [f32; 4],
    pub dark_color: Option<[f32; 3]>,
    pub attachment: Option<String>,
    pub blend_mode: SlotBlendMode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineIKConstraint {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<usize>,
    pub target: usize,
    pub mix: f32,
    pub softness: f32,
    pub bend_direction: i8,
    pub compress: bool,
    pub stretch: bool,
    pub uniform: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineTransformConstraint {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<usize>,
    pub target: usize,
    /// Rotation offset in degrees.
    pub rotation: f32,
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    /// Y shear offset in degrees.
    pub shear_y: f32,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
    pub mix_scale_x: f32,
    pub mix_scale_y: f32,
    pub mix_shear_y: f32,
    pub local: bool,
    pub relative: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpinePathConstraint {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<usize>,
    pub target_slot: usize,
    pub position_mode: PathPositionMode,
    pub spacing_mode: PathSpacingMode,
    pub rotate_mode: PathRotateMode,
    /// Rotation offset in degrees.
    pub offset_rotation: f32,
    pub position: f32,
    pub spacing: f32,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpinePhysicsConstraint {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bone: usize,
    pub x: f32,
    pub y: f32,
    pub rotate: f32,
    pub scale_x: f32,
    pub shear_x: f32,
    pub limit: f32,
    pub step: f32,
    pub inertia: f32,
    pub strength: f32,
    pub damping: f32,
    pub mass_inverse: f32,
    pub wind: f32,
    pub gravity: f32,
    pub mix: f32,
    pub x_global: bool,
    pub y_global: bool,
    pub rotate_global: bool,
    pub scale_x_global: bool,
    pub shear_x_global: bool,
    pub wind_global: bool,
    pub gravity_global: bool,
    pub mix_global: bool,
}

pub const MAX_SEQUENCE_DIGITS: u32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpineSequence {
    pub count: u32,
    pub start: u32,
    pub digits: u32,
    pub setup_index: u32,
}

impl SpineSequence {
    /// Formats the frame region name for `frame_offset` (`0..count`).
    pub fn frame_path(&self, base_path: &str, frame_offset: u32) -> String {
        let number = self.start.saturating_add(frame_offset);
        let width = self.digits.min(MAX_SEQUENCE_DIGITS) as usize;
        if width > 0 {
            format!("{base_path}{number:0width$}")
        } else {
            format!("{base_path}{number}")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpineVertexWeight {
    pub bone: usize,
    pub x: f32,
    pub y: f32,
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpineVertices {
    Unweighted(Vec<[f32; 2]>),
    Weighted(Vec<Vec<SpineVertexWeight>>),
}

impl SpineVertices {
    pub fn vertex_count(&self) -> usize {
        match self {
            Self::Unweighted(points) => points.len(),
            Self::Weighted(verts) => verts.len(),
        }
    }

    pub fn bind_entry_count(&self) -> usize {
        match self {
            Self::Unweighted(points) => points.len(),
            Self::Weighted(verts) => verts.iter().map(Vec::len).sum(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpineAttachment {
    Region {
        path: String,
        x: f32,
        y: f32,
        scale_x: f32,
        scale_y: f32,
        rotation: f32,
        width: f32,
        height: f32,
        color: [f32; 4],
        sequence: Option<SpineSequence>,
    },
    Mesh {
        path: String,
        uvs: Vec<[f32; 2]>,
        vertices: SpineVertices,
        triangles: Vec<u16>,
        hull_length: u16,
        color: [f32; 4],
        sequence: Option<SpineSequence>,
    },
    LinkedMesh {
        path: String,
        skin: Option<String>,
        parent: String,
        timelines: bool,
        color: [f32; 4],
        sequence: Option<SpineSequence>,
    },
    BoundingBox {
        vertices: SpineVertices,
    },
    Path {
        vertices: SpineVertices,
        lengths: Vec<f32>,
        closed: bool,
        constant_speed: bool,
    },
    Point {
        x: f32,
        y: f32,
        rotation: f32,
    },
    Clipping {
        end_slot: Option<usize>,
        vertices: SpineVertices,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineSkinAttachment {
    pub slot: usize,
    pub name: String,
    pub attachment: SpineAttachment,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineSkin {
    pub name: String,
    pub bones: Vec<usize>,
    pub ik_constraints: Vec<usize>,
    pub transform_constraints: Vec<usize>,
    pub path_constraints: Vec<usize>,
    pub physics_constraints: Vec<usize>,
    pub attachments: Vec<SpineSkinAttachment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineEventData {
    pub name: String,
    pub int_value: i32,
    pub float_value: f32,
    pub string_value: String,
    pub audio_path: String,
    pub volume: f32,
    pub balance: f32,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub enum SpineCurveSegment {
    #[default]
    Linear,
    Stepped,
    /// Per-channel `[cx1, cy1, cx2, cy2]` handles in the timeline's source units.
    Bezier(Vec<[f32; 4]>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineCurveKey {
    pub time: f32,
    pub values: Vec<f32>,
    pub curve: SpineCurveSegment,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineIKKey {
    pub time: f32,
    pub mix: f32,
    pub softness: f32,
    pub bend_direction: i8,
    pub compress: bool,
    pub stretch: bool,
    pub curve: SpineCurveSegment,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineDeformKey {
    pub time: f32,
    /// Flat float offset into `[x0, y0, x1, y1, ...]`.
    pub float_offset: usize,
    pub deltas: Vec<f32>,
    pub curve: SpineCurveSegment,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineSequenceKey {
    pub time: f32,
    pub mode: SequenceMode2D,
    pub index: u32,
    pub delay: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineDrawOrderKey {
    pub time: f32,
    pub offsets: Vec<(usize, i32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineEventKey {
    pub time: f32,
    pub event_index: usize,
    pub int_value: i32,
    pub float_value: f32,
    pub string_value: String,
    pub volume: f32,
    pub balance: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpineTimeline {
    BoneRotate {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneTranslate {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneTranslateX {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneTranslateY {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneScale {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneScaleX {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneScaleY {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneShear {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneShearX {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneShearY {
        bone: usize,
        keys: Vec<SpineCurveKey>,
    },
    BoneInherit {
        bone: usize,
        keys: Vec<(f32, BoneInheritMode)>,
    },
    SlotAttachment {
        slot: usize,
        keys: Vec<(f32, Option<String>)>,
    },
    SlotRgba {
        slot: usize,
        keys: Vec<SpineCurveKey>,
    },
    SlotRgb {
        slot: usize,
        keys: Vec<SpineCurveKey>,
    },
    SlotAlpha {
        slot: usize,
        keys: Vec<SpineCurveKey>,
    },
    SlotRgba2 {
        slot: usize,
        keys: Vec<SpineCurveKey>,
    },
    SlotRgb2 {
        slot: usize,
        keys: Vec<SpineCurveKey>,
    },
    IK {
        constraint: usize,
        keys: Vec<SpineIKKey>,
    },
    Transform {
        constraint: usize,
        keys: Vec<SpineCurveKey>,
    },
    PathPosition {
        constraint: usize,
        keys: Vec<SpineCurveKey>,
    },
    PathSpacing {
        constraint: usize,
        keys: Vec<SpineCurveKey>,
    },
    PathMix {
        constraint: usize,
        keys: Vec<SpineCurveKey>,
    },
    Physics {
        constraint: Option<usize>,
        channel: PhysicsChannel2D,
        keys: Vec<SpineCurveKey>,
    },
    PhysicsReset {
        constraint: Option<usize>,
        times: Vec<f32>,
    },
    Deform {
        skin: String,
        slot: usize,
        attachment: String,
        keys: Vec<SpineDeformKey>,
    },
    Sequence {
        skin: String,
        slot: usize,
        attachment: String,
        keys: Vec<SpineSequenceKey>,
    },
    DrawOrder {
        keys: Vec<SpineDrawOrderKey>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpineAnimation {
    pub name: String,
    pub timelines: Vec<SpineTimeline>,
    pub events: Vec<SpineEventKey>,
}

/// Complete parsed Spine 4.2 skeleton, skins, events, and animations.
#[derive(Debug, Clone, PartialEq)]
pub struct SpineData {
    pub header: SpineHeader,
    pub bones: Vec<SpineBone>,
    pub slots: Vec<SpineSlot>,
    pub ik_constraints: Vec<SpineIKConstraint>,
    pub transform_constraints: Vec<SpineTransformConstraint>,
    pub path_constraints: Vec<SpinePathConstraint>,
    pub physics_constraints: Vec<SpinePhysicsConstraint>,
    pub skins: Vec<SpineSkin>,
    pub events: Vec<SpineEventData>,
    pub animations: Vec<SpineAnimation>,
}

pub(crate) fn parse_hex_rgba(hex: &str, field: &'static str) -> Result<[f32; 4], SpineFormatError> {
    if hex.len() != 8 || !hex.is_ascii() {
        return Err(SpineFormatError::InvalidHexColor {
            field,
            value: hex.to_owned(),
        });
    }
    let r = parse_hex_byte(&hex[0..2], field, hex)?;
    let g = parse_hex_byte(&hex[2..4], field, hex)?;
    let b = parse_hex_byte(&hex[4..6], field, hex)?;
    let a = parse_hex_byte(&hex[6..8], field, hex)?;
    Ok([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0])
}

pub(crate) fn parse_hex_rgb(hex: &str, field: &'static str) -> Result<[f32; 3], SpineFormatError> {
    if hex.len() != 6 || !hex.is_ascii() {
        return Err(SpineFormatError::InvalidHexColor {
            field,
            value: hex.to_owned(),
        });
    }
    let r = parse_hex_byte(&hex[0..2], field, hex)?;
    let g = parse_hex_byte(&hex[2..4], field, hex)?;
    let b = parse_hex_byte(&hex[4..6], field, hex)?;
    Ok([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
}

fn parse_hex_byte(slice: &str, field: &'static str, full: &str) -> Result<u8, SpineFormatError> {
    u8::from_str_radix(slice, 16).map_err(|_| SpineFormatError::InvalidHexColor {
        field,
        value: full.to_owned(),
    })
}

pub(crate) fn validate_spine_version(version: &str) -> Result<(), SpineFormatError> {
    if version.is_empty() || version.starts_with("4.2") {
        Ok(())
    } else {
        Err(SpineFormatError::UnsupportedVersion {
            version: version.to_owned(),
        })
    }
}
