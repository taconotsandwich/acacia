use acacia_core::engine::{TextureRefWireError, ToGlam, asset_id_as_bytes, texture_ref_to_wire};
use acacia_core::{Color, NodePose3D, TextureRef};
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::style::GizmoStyle;

mod decoder;

/// Binary stream magic bytes (`"AGZM"`).
pub const GIZMO_STREAM_MAGIC: [u8; 4] = *b"AGZM";
/// Binary stream format version.
pub const GIZMO_STREAM_VERSION: u16 = 0;
/// Bytes of magic, version and flags ahead of a stream's commands.
const GIZMO_STREAM_HEADER_BYTES: usize = 8;
/// Hard cap on variable-length point/index arrays per command.
pub const MAX_COMMAND_ELEMENTS: usize = 262_144;
/// Hard cap on style or matrix stack nesting depth.
pub const MAX_STACK_DEPTH: usize = 64;

/// Binary stream opcodes shared by managed/native FFI producers and [`GizmoCommandDecoder`].
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoOpcode {
    PushStyle = 0x01,
    PopStyle = 0x02,
    PushMatrix = 0x03,
    PopMatrix = 0x04,
    Stamp = 0x05,

    Line2D = 0x10,
    Ray2D = 0x11,
    Polyline2D = 0x12,
    Circle2D = 0x13,
    CircleFilled2D = 0x14,
    Arc2D = 0x15,
    Sector2D = 0x16,
    Annulus2D = 0x17,
    Rect2D = 0x18,
    RectFilled2D = 0x19,
    Capsule2D = 0x1A,
    Polygon2D = 0x1B,
    Arrow2D = 0x1C,
    Cross2D = 0x1D,
    Marker2D = 0x1E,
    Grid2D = 0x1F,
    Bezier2D = 0x20,
    Axes2D = 0x21,
    Triangle2D = 0x22,

    Line3D = 0x30,
    Ray3D = 0x31,
    Polyline3D = 0x32,
    Circle3D = 0x33,
    CircleFilled3D = 0x34,
    Arc3D = 0x35,
    Sector3D = 0x36,
    WireBox3D = 0x37,
    Box3D = 0x38,
    WireSphere3D = 0x39,
    Sphere3D = 0x3A,
    Capsule3D = 0x3B,
    Cylinder3D = 0x3C,
    Cone3D = 0x3D,
    Frustum3D = 0x3E,
    Plane3D = 0x3F,
    Arrow3D = 0x40,
    Cross3D = 0x41,
    Marker3D = 0x42,
    Grid3D = 0x43,
    Axes3D = 0x44,
    Bezier3D = 0x45,
    WireMesh3D = 0x46,
    Mesh3D = 0x47,
    Triangle3D = 0x48,

    Icon = 0x50,
    Label = 0x51,
}

impl GizmoOpcode {
    fn from_u8(byte: u8) -> Option<Self> {
        match byte {
            0x01 => Some(Self::PushStyle),
            0x02 => Some(Self::PopStyle),
            0x03 => Some(Self::PushMatrix),
            0x04 => Some(Self::PopMatrix),
            0x05 => Some(Self::Stamp),
            0x10 => Some(Self::Line2D),
            0x11 => Some(Self::Ray2D),
            0x12 => Some(Self::Polyline2D),
            0x13 => Some(Self::Circle2D),
            0x14 => Some(Self::CircleFilled2D),
            0x15 => Some(Self::Arc2D),
            0x16 => Some(Self::Sector2D),
            0x17 => Some(Self::Annulus2D),
            0x18 => Some(Self::Rect2D),
            0x19 => Some(Self::RectFilled2D),
            0x1A => Some(Self::Capsule2D),
            0x1B => Some(Self::Polygon2D),
            0x1C => Some(Self::Arrow2D),
            0x1D => Some(Self::Cross2D),
            0x1E => Some(Self::Marker2D),
            0x1F => Some(Self::Grid2D),
            0x20 => Some(Self::Bezier2D),
            0x21 => Some(Self::Axes2D),
            0x22 => Some(Self::Triangle2D),
            0x30 => Some(Self::Line3D),
            0x31 => Some(Self::Ray3D),
            0x32 => Some(Self::Polyline3D),
            0x33 => Some(Self::Circle3D),
            0x34 => Some(Self::CircleFilled3D),
            0x35 => Some(Self::Arc3D),
            0x36 => Some(Self::Sector3D),
            0x37 => Some(Self::WireBox3D),
            0x38 => Some(Self::Box3D),
            0x39 => Some(Self::WireSphere3D),
            0x3A => Some(Self::Sphere3D),
            0x3B => Some(Self::Capsule3D),
            0x3C => Some(Self::Cylinder3D),
            0x3D => Some(Self::Cone3D),
            0x3E => Some(Self::Frustum3D),
            0x3F => Some(Self::Plane3D),
            0x40 => Some(Self::Arrow3D),
            0x41 => Some(Self::Cross3D),
            0x42 => Some(Self::Marker3D),
            0x43 => Some(Self::Grid3D),
            0x44 => Some(Self::Axes3D),
            0x45 => Some(Self::Bezier3D),
            0x46 => Some(Self::WireMesh3D),
            0x47 => Some(Self::Mesh3D),
            0x48 => Some(Self::Triangle3D),
            0x50 => Some(Self::Icon),
            0x51 => Some(Self::Label),
            _ => None,
        }
    }
}

/// Errors raised while decoding a binary gizmo command stream.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GizmoCodecError {
    #[error("gizmo stream truncated before 8-byte header")]
    TruncatedHeader,
    #[error("invalid gizmo stream magic: {0:?}")]
    InvalidMagic([u8; 4]),
    #[error("unsupported gizmo stream version: {0}")]
    UnsupportedVersion(u16),
    #[error("gizmo stream dimension mismatch (expected 2D={expected_2d}, got 2D={actual_2d})")]
    DimensionMismatch { expected_2d: bool, actual_2d: bool },
    #[error("unexpected EOF while reading gizmo command")]
    UnexpectedEof,
    #[error("unknown gizmo command opcode: 0x{0:02x}")]
    UnknownOpcode(u8),
    #[error("invalid {0} tag: {1}")]
    InvalidEnumTag(&'static str, u8),
    #[error("gizmo command contains NaN or infinite float")]
    NonFiniteFloat,
    #[error("gizmo label contains invalid UTF-8")]
    InvalidUtf8,
    #[error("invalid gizmo icon texture: {0}")]
    InvalidTexture(TextureRefWireError),
    #[error("gizmo element count {0} exceeds maximum {max}", max = MAX_COMMAND_ELEMENTS)]
    CountOverflow(usize),
    #[error("gizmo style/matrix stack exceeded maximum depth {max}", max = MAX_STACK_DEPTH)]
    StackOverflow,
    #[error("gizmo style/matrix pop without matching push")]
    StackUnderflow,
    #[error("a retained gizmo stamps another one")]
    NestedStamp,
    #[error("unbalanced gizmo stacks at EOF (style={style_depth}, matrix={matrix_depth})")]
    UnbalancedStack { style_depth: usize, matrix_depth: usize },
}

/// Flat little-endian encoder for building binary gizmo command batches.
#[derive(Clone, Debug)]
pub struct GizmoCommandEncoder {
    buf: Vec<u8>,
}

impl GizmoCommandEncoder {
    /// Start an encoded command batch (`is_2d = true` targets [`crate::Gizmos2D`],
    /// `false` targets [`crate::Gizmos3D`]).
    #[must_use]
    pub fn new(is_2d: bool) -> Self {
        let mut buf = Vec::with_capacity(256);
        buf.extend_from_slice(&GIZMO_STREAM_MAGIC);
        buf.extend_from_slice(&GIZMO_STREAM_VERSION.to_le_bytes());
        let flags: u16 = u16::from(is_2d);
        buf.extend_from_slice(&flags.to_le_bytes());
        Self { buf }
    }

    /// Borrow the serialized byte buffer.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    /// Consume the encoder and return owned bytes.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn push_style(&mut self, style: GizmoStyle) {
        self.push_op(GizmoOpcode::PushStyle);
        self.push_color(style.color);
        self.push_f32(style.line_width_px);
        self.push_u8(crate::engine::depth_mode_tag(style.depth_mode));
        self.push_u8(style.line_style as u8);
        self.push_u8(style.join as u8);
        self.push_u8(style.cap as u8);
        self.push_f32(style.dash_period_px);
        self.push_f32(style.duration_secs);
        self.push_f32(crate::engine::depth_mode_occluded_alpha(style.depth_mode));
        self.push_u16(style.group.0);
        self.push_u32(style.layer_mask.value());
    }

    pub fn pop_style(&mut self) {
        self.push_op(GizmoOpcode::PopStyle);
    }

    pub fn push_matrix(&mut self, matrix: Mat4) {
        self.push_op(GizmoOpcode::PushMatrix);
        for v in matrix.to_cols_array() {
            self.push_f32(v);
        }
    }

    pub fn pop_matrix(&mut self) {
        self.push_op(GizmoOpcode::PopMatrix);
    }

    /// Stamp the gizmo `recorded` holds at `pose`: a length, then its commands
    /// without their stream header. Its shapes keep the styles they were
    /// recorded with.
    pub fn stamp(&mut self, pose: Mat4, recorded: &Self) {
        let body = &recorded.buf[GIZMO_STREAM_HEADER_BYTES..];
        self.push_op(GizmoOpcode::Stamp);
        for v in pose.to_cols_array() {
            self.push_f32(v);
        }
        self.push_u32(body.len() as u32);
        self.buf.extend_from_slice(body);
    }

    pub fn line_2d(&mut self, a: Vec2, b: Vec2, color: Color) {
        self.push_op(GizmoOpcode::Line2D);
        self.push_vec2(a);
        self.push_vec2(b);
        self.push_color(color);
    }

    pub fn triangle_2d(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        self.push_op(GizmoOpcode::Triangle2D);
        self.push_vec2(a);
        self.push_vec2(b);
        self.push_vec2(c);
        self.push_color(color);
    }

    pub fn circle_2d(&mut self, center: Vec2, radius: f32, filled: bool, color: Color) {
        self.push_op(if filled {
            GizmoOpcode::CircleFilled2D
        } else {
            GizmoOpcode::Circle2D
        });
        self.push_vec2(center);
        self.push_f32(radius);
        self.push_color(color);
    }

    pub fn rect_2d(&mut self, center: Vec2, size: Vec2, angle_rad: f32, filled: bool, color: Color) {
        self.push_op(if filled {
            GizmoOpcode::RectFilled2D
        } else {
            GizmoOpcode::Rect2D
        });
        self.push_vec2(center);
        self.push_vec2(size);
        self.push_f32(angle_rad);
        self.push_color(color);
    }

    pub fn polyline_2d(&mut self, points: &[Vec2], closed: bool, color: Color) {
        self.push_op(GizmoOpcode::Polyline2D);
        self.push_u8(u8::from(closed));
        self.push_u32(points.len() as u32);
        for &p in points {
            self.push_vec2(p);
        }
        self.push_color(color);
    }

    pub fn line_3d(&mut self, a: Vec3, b: Vec3, color: Color) {
        self.push_op(GizmoOpcode::Line3D);
        self.push_vec3(a);
        self.push_vec3(b);
        self.push_color(color);
    }

    pub fn triangle_3d(&mut self, a: Vec3, b: Vec3, c: Vec3, color: Color) {
        self.push_op(GizmoOpcode::Triangle3D);
        self.push_vec3(a);
        self.push_vec3(b);
        self.push_vec3(c);
        self.push_color(color);
    }

    pub fn box_3d(&mut self, pose: NodePose3D, size: Vec3, filled: bool, color: Color) {
        self.push_op(if filled {
            GizmoOpcode::Box3D
        } else {
            GizmoOpcode::WireBox3D
        });
        self.push_vec3(pose.position.to_glam());
        self.push_quat(pose.rotation.to_glam());
        self.push_vec3(size * pose.scale.to_glam());
        self.push_color(color);
    }

    pub fn sphere_3d(&mut self, center: Vec3, radius: f32, filled: bool, color: Color) {
        self.push_op(if filled {
            GizmoOpcode::Sphere3D
        } else {
            GizmoOpcode::WireSphere3D
        });
        self.push_vec3(center);
        self.push_f32(radius);
        self.push_color(color);
    }

    pub fn polyline_3d(&mut self, points: &[Vec3], closed: bool, color: Color) {
        self.push_op(GizmoOpcode::Polyline3D);
        self.push_u8(u8::from(closed));
        self.push_u32(points.len() as u32);
        for &p in points {
            self.push_vec3(p);
        }
        self.push_color(color);
    }

    pub fn label(&mut self, position: Vec3, text: &str, font_size_px: f32, color: Color) {
        self.push_op(GizmoOpcode::Label);
        self.push_vec3(position);
        self.push_f32(font_size_px);
        self.push_color(color);
        let bytes = text.as_bytes();
        self.push_u32(bytes.len() as u32);
        self.buf.extend_from_slice(bytes);
    }

    /// Encode an icon of `texture`: its wire kind byte, its handle bits and its
    /// asset id bytes, as `texture_ref_to_wire` gives them.
    pub fn icon(&mut self, position: Vec3, texture: TextureRef, size_px: f32, tint: Color) {
        self.push_op(GizmoOpcode::Icon);
        self.push_vec3(position);
        let (kind, handle, asset_id) = texture_ref_to_wire(texture);
        self.push_u8(kind);
        self.push_u64(handle);
        self.buf.extend_from_slice(asset_id_as_bytes(&asset_id));
        self.push_f32(size_px);
        self.push_color(tint);
    }

    fn push_op(&mut self, op: GizmoOpcode) {
        self.buf.push(op as u8);
    }

    fn push_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    fn push_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn push_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn push_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn push_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn push_vec2(&mut self, v: Vec2) {
        self.push_f32(v.x);
        self.push_f32(v.y);
    }

    fn push_vec3(&mut self, v: Vec3) {
        self.push_f32(v.x);
        self.push_f32(v.y);
        self.push_f32(v.z);
    }

    fn push_quat(&mut self, q: Quat) {
        self.push_f32(q.x);
        self.push_f32(q.y);
        self.push_f32(q.z);
        self.push_f32(q.w);
    }

    fn push_color(&mut self, c: Color) {
        self.push_f32(c.r());
        self.push_f32(c.g());
        self.push_f32(c.b());
        self.push_f32(c.a());
    }
}

/// Validating reader applying binary command batches into [`crate::Gizmos2D`] or [`crate::Gizmos3D`].
pub struct GizmoCommandDecoder<'a> {
    bytes: &'a [u8],
    offset: usize,
}
