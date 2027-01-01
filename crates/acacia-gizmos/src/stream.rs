use acacia_core::{Color, TextureRef};
use acacia_ecs::Resource;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::config::GizmoGroupConfig;
use crate::style::{GizmoCap, GizmoDepthMode, GizmoGroup, GizmoLineJoin, GizmoLineStyle, GizmoStyle};

const DEPTH_MASK: u32 = 0b11;
const LINE_STYLE_SHIFT: u32 = 2;
const CAP_SHIFT: u32 = 4;
const JOIN_SHIFT: u32 = 7;
const IS_2D_BIT: u32 = 1 << 9;
const OCCLUDED_ALPHA_SHIFT: u32 = 16;

/// Pack `style` metadata and 2D/3D origin bit into a compact `u32` GPU flag word.
#[must_use]
pub fn pack_style_flags(style: GizmoStyle, is_2d: bool) -> u32 {
    let alpha_u8 = (crate::engine::depth_mode_occluded_alpha(style.depth_mode) * 255.0).round() as u32;
    let depth_bits = u32::from(crate::engine::depth_mode_tag(style.depth_mode)) & DEPTH_MASK;
    let line_bits = (u32::from(style.line_style as u8) & 0b11) << LINE_STYLE_SHIFT;
    let cap_bits = (u32::from(style.cap as u8) & 0b111) << CAP_SHIFT;
    let join_bits = (u32::from(style.join as u8) & 0b11) << JOIN_SHIFT;
    let dim_bit = if is_2d { IS_2D_BIT } else { 0 };
    depth_bits | line_bits | cap_bits | join_bits | dim_bit | ((alpha_u8 & 0xFF) << OCCLUDED_ALPHA_SHIFT)
}

/// Extract depth-mode tag (`0 = DepthTested`, `1 = Occluded`, `2 = Overlay`) from `flags`.
#[must_use]
pub const fn unpack_depth_mode_tag(flags: u32) -> u8 {
    (flags & DEPTH_MASK) as u8
}

/// Extract line dash pattern from `flags`.
#[must_use]
pub const fn unpack_line_style(flags: u32) -> GizmoLineStyle {
    match (flags >> LINE_STYLE_SHIFT) & 0b11 {
        1 => GizmoLineStyle::Dashed,
        2 => GizmoLineStyle::Dotted,
        _ => GizmoLineStyle::Solid,
    }
}

/// Extract endpoint cap mode from `flags`.
#[must_use]
pub const fn unpack_cap(flags: u32) -> GizmoCap {
    match (flags >> CAP_SHIFT) & 0b111 {
        1 => GizmoCap::Arrow,
        2 => GizmoCap::Dot,
        3 => GizmoCap::Tick,
        4 => GizmoCap::Diamond,
        _ => GizmoCap::None,
    }
}

/// Extract corner join mode from `flags`.
#[must_use]
pub const fn unpack_join(flags: u32) -> GizmoLineJoin {
    match (flags >> JOIN_SHIFT) & 0b11 {
        1 => GizmoLineJoin::Bevel,
        2 => GizmoLineJoin::Round,
        _ => GizmoLineJoin::Miter,
    }
}

/// Returns `true` when `flags` marks a 2D view primitive.
#[must_use]
pub const fn unpack_is_2d(flags: u32) -> bool {
    (flags & IS_2D_BIT) != 0
}

/// Extract normalized `0..=1` occluded alpha multiplier from `flags`.
#[must_use]
pub fn unpack_occluded_alpha(flags: u32) -> f32 {
    ((flags >> OCCLUDED_ALPHA_SHIFT) & 0xFF) as f32 / 255.0
}

/// Override depth mode inside an existing packed flag word.
#[must_use]
pub fn with_depth_override(flags: u32, depth_mode: GizmoDepthMode) -> u32 {
    let alpha_u8 = (crate::engine::depth_mode_occluded_alpha(depth_mode) * 255.0).round() as u32;
    let cleared = flags & !DEPTH_MASK & !(0xFF << OCCLUDED_ALPHA_SHIFT);
    cleared
        | (u32::from(crate::engine::depth_mode_tag(depth_mode)) & DEPTH_MASK)
        | ((alpha_u8 & 0xFF) << OCCLUDED_ALPHA_SHIFT)
}

/// Override dimension bit inside an existing packed flag word.
#[must_use]
pub const fn with_is_2d(flags: u32, is_2d: bool) -> u32 {
    if is_2d { flags | IS_2D_BIT } else { flags & !IS_2D_BIT }
}

/// GPU-ready screen-space SDF line segment record (64 bytes, 16-byte aligned).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct GizmoSegment {
    /// Start position (`xyz`) and cumulative arc-length offset at start (`w`).
    pub a: [f32; 4],
    /// End position (`xyz`) and cumulative arc-length offset at end (`w`).
    pub b: [f32; 4],
    /// Linear-light RGBA color.
    pub color: [f32; 4],
    /// Stroke width in logical pixels.
    pub width_px: f32,
    /// Pattern period in logical pixels for dashed/dotted lines.
    pub dash_period_px: f32,
    /// Bit-packed depth mode, line style, join, cap, dimension, and occluded alpha.
    pub style_flags: u32,
    /// Camera visibility layer mask.
    pub layer_mask: u32,
}

/// GPU-ready translucent/solid triangle record (80 bytes, 16-byte aligned).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct GizmoTriangle {
    pub p0: [f32; 4],
    pub p1: [f32; 4],
    pub p2: [f32; 4],
    pub color: [f32; 4],
    pub style_flags: u32,
    pub layer_mask: u32,
    pub _pad0: u32,
    pub _pad1: u32,
}

/// GPU-ready billboarded SDF marker record (48 bytes, 16-byte aligned).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct GizmoMarker {
    /// World position (`xyz`) and diameter in logical pixels (`w`).
    pub pos_size: [f32; 4],
    /// Linear-light RGBA color.
    pub color: [f32; 4],
    /// Marker shape discriminant (`GizmoMarkerShape as u32`).
    pub shape: u32,
    /// Bit-packed style flags.
    pub style_flags: u32,
    /// Camera visibility layer mask.
    pub layer_mask: u32,
    pub _pad: u32,
}

/// Deferred world-space icon draw: a billboard of `texture`, `size_px`
/// logical pixels across. The drawing calls record none for a nil texture.
#[derive(Clone, Debug, PartialEq)]
pub struct GizmoIconDraw {
    pub position: Vec3,
    pub texture: TextureRef,
    pub size_px: f32,
    pub color: Color,
    pub depth_mode: GizmoDepthMode,
    pub layer_mask: u32,
    pub is_2d: bool,
}

/// Deferred world-space text label draw consumed by editor overlay systems.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GizmoTextLabel {
    pub position: Vec3,
    pub text: String,
    pub color: Color,
    pub font_size_px: f32,
    pub depth_mode: GizmoDepthMode,
    pub layer_mask: u32,
    pub is_2d: bool,
}

/// Transformation and filtering parameters for [`GizmoPrimitiveBatch::extend_filtered`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoBatchTransform {
    pub matrix: Mat4,
    pub tint: Option<Color>,
    pub line_width_scale: f32,
    pub group: GizmoGroupConfig,
    pub layer_override: Option<u32>,
    pub is_2d_override: Option<bool>,
}

impl Default for GizmoBatchTransform {
    fn default() -> Self {
        Self {
            matrix: Mat4::IDENTITY,
            tint: None,
            line_width_scale: 1.0,
            group: GizmoGroupConfig::default(),
            layer_override: None,
            is_2d_override: None,
        }
    }
}

/// Collection of tessellated gizmo primitives ready for transformation or GPU upload.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GizmoPrimitiveBatch {
    pub segments: Vec<GizmoSegment>,
    pub triangles: Vec<GizmoTriangle>,
    pub markers: Vec<GizmoMarker>,
    pub icons: Vec<GizmoIconDraw>,
    pub labels: Vec<GizmoTextLabel>,
}

impl GizmoPrimitiveBatch {
    /// Returns `true` when every primitive buffer is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
            && self.triangles.is_empty()
            && self.markers.is_empty()
            && self.icons.is_empty()
            && self.labels.is_empty()
    }

    /// Remove all queued primitives without freeing heap capacity.
    pub fn clear(&mut self) {
        self.segments.clear();
        self.triangles.clear();
        self.markers.clear();
        self.icons.clear();
        self.labels.clear();
    }

    /// How many primitives of each kind the batch holds.
    pub(crate) fn mark(&self) -> [usize; 5] {
        [
            self.segments.len(),
            self.triangles.len(),
            self.markers.len(),
            self.icons.len(),
            self.labels.len(),
        ]
    }

    /// Drop every primitive recorded after `mark`.
    pub(crate) fn truncate(&mut self, mark: [usize; 5]) {
        let [segments, triangles, markers, icons, labels] = mark;
        self.segments.truncate(segments);
        self.triangles.truncate(triangles);
        self.markers.truncate(markers);
        self.icons.truncate(icons);
        self.labels.truncate(labels);
    }

    /// Whether every number of the primitives recorded after `mark` is finite.
    pub(crate) fn is_finite_from(&self, mark: [usize; 5]) -> bool {
        let [segments, triangles, markers, icons, labels] = mark;
        let finite = |values: &[f32]| values.iter().all(|value| value.is_finite());
        self.segments[segments..].iter().all(|segment| {
            finite(&segment.a) && finite(&segment.b) && finite(&[segment.width_px, segment.dash_period_px])
        }) && self.triangles[triangles..]
            .iter()
            .all(|triangle| finite(&triangle.p0) && finite(&triangle.p1) && finite(&triangle.p2))
            && self.markers[markers..].iter().all(|marker| finite(&marker.pos_size))
            && self.icons[icons..]
                .iter()
                .all(|icon| icon.position.is_finite() && icon.size_px.is_finite())
            && self.labels[labels..]
                .iter()
                .all(|label| label.position.is_finite() && label.font_size_px.is_finite())
    }

    /// Append a clone of `other` verbatim.
    pub fn extend(&mut self, other: &Self) {
        self.segments.extend_from_slice(&other.segments);
        self.triangles.extend_from_slice(&other.triangles);
        self.markers.extend_from_slice(&other.markers);
        self.icons.extend(other.icons.iter().cloned());
        self.labels.extend(other.labels.iter().cloned());
    }

    /// Transform `other` by `transform`, applying optional tint, group overrides, and layer mask.
    pub fn extend_filtered(&mut self, other: &Self, transform: &GizmoBatchTransform) {
        if !transform.group.enabled || transform.group.opacity <= 0.0 || other.is_empty() {
            return;
        }
        let matrix = transform.matrix;
        let tint_linear = transform.tint.unwrap_or(Color::WHITE).to_linear();
        let tint_rgba = Vec4::new(
            tint_linear.x,
            tint_linear.y,
            tint_linear.z,
            tint_linear.w * transform.group.opacity.clamp(0.0, 1.0),
        );
        let width_scale = (transform.line_width_scale * transform.group.line_width_scale).max(0.05);
        let depth_override = transform.group.depth_override;
        let is_2d_override = transform.is_2d_override;
        let layer_override = transform.layer_override;

        self.segments.extend(other.segments.iter().map(|seg| {
            let a = transform_point(matrix, seg.a);
            let b = transform_point(matrix, seg.b);
            let color = Vec4::from_array(seg.color) * tint_rgba;
            GizmoSegment {
                a: [a.x, a.y, a.z, seg.a[3]],
                b: [b.x, b.y, b.z, seg.b[3]],
                color: color.to_array(),
                width_px: (seg.width_px * width_scale).max(0.25),
                dash_period_px: seg.dash_period_px,
                style_flags: apply_flag_overrides(seg.style_flags, depth_override, is_2d_override),
                layer_mask: layer_override.unwrap_or(seg.layer_mask),
            }
        }));

        self.triangles.extend(other.triangles.iter().map(|tri| {
            let p0 = transform_point(matrix, tri.p0);
            let p1 = transform_point(matrix, tri.p1);
            let p2 = transform_point(matrix, tri.p2);
            let color = Vec4::from_array(tri.color) * tint_rgba;
            GizmoTriangle {
                p0: [p0.x, p0.y, p0.z, 1.0],
                p1: [p1.x, p1.y, p1.z, 1.0],
                p2: [p2.x, p2.y, p2.z, 1.0],
                color: color.to_array(),
                style_flags: apply_flag_overrides(tri.style_flags, depth_override, is_2d_override),
                layer_mask: layer_override.unwrap_or(tri.layer_mask),
                _pad0: 0,
                _pad1: 0,
            }
        }));

        self.markers.extend(other.markers.iter().map(|marker| {
            let p = matrix.transform_point3(Vec3::new(marker.pos_size[0], marker.pos_size[1], marker.pos_size[2]));
            let color = Vec4::from_array(marker.color) * tint_rgba;
            GizmoMarker {
                pos_size: [p.x, p.y, p.z, marker.pos_size[3]],
                color: color.to_array(),
                shape: marker.shape,
                style_flags: apply_flag_overrides(marker.style_flags, depth_override, is_2d_override),
                layer_mask: layer_override.unwrap_or(marker.layer_mask),
                _pad: 0,
            }
        }));

        let srgb_tint = transform.tint.unwrap_or(Color::WHITE);
        let opacity = transform.group.opacity.clamp(0.0, 1.0);
        self.icons.extend(other.icons.iter().map(|icon| GizmoIconDraw {
            position: matrix.transform_point3(icon.position),
            texture: icon.texture,
            size_px: icon.size_px,
            color: acacia_core::engine::color(
                icon.color.r() * srgb_tint.r(),
                icon.color.g() * srgb_tint.g(),
                icon.color.b() * srgb_tint.b(),
                icon.color.a() * srgb_tint.a() * opacity,
            ),
            depth_mode: depth_override.unwrap_or(icon.depth_mode),
            layer_mask: layer_override.unwrap_or(icon.layer_mask),
            is_2d: is_2d_override.unwrap_or(icon.is_2d),
        }));

        self.labels.extend(other.labels.iter().map(|label| GizmoTextLabel {
            position: matrix.transform_point3(label.position),
            text: label.text.clone(),
            color: acacia_core::engine::color(
                label.color.r() * srgb_tint.r(),
                label.color.g() * srgb_tint.g(),
                label.color.b() * srgb_tint.b(),
                label.color.a() * srgb_tint.a() * opacity,
            ),
            font_size_px: label.font_size_px,
            depth_mode: depth_override.unwrap_or(label.depth_mode),
            layer_mask: layer_override.unwrap_or(label.layer_mask),
            is_2d: is_2d_override.unwrap_or(label.is_2d),
        }));
    }
}

fn transform_point(matrix: Mat4, p: [f32; 4]) -> Vec3 {
    matrix.transform_point3(Vec3::new(p[0], p[1], p[2]))
}

fn apply_flag_overrides(mut flags: u32, depth_override: Option<GizmoDepthMode>, is_2d_override: Option<bool>) -> u32 {
    if let Some(depth) = depth_override {
        flags = with_depth_override(flags, depth);
    }
    if let Some(is_2d) = is_2d_override {
        flags = with_is_2d(flags, is_2d);
    }
    flags
}

/// Frame-collected gizmo primitives consumed by `acacia-render` GPU passes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GizmoRenderFrame {
    pub batch_2d: GizmoPrimitiveBatch,
    pub batch_3d: GizmoPrimitiveBatch,
}

impl GizmoRenderFrame {
    /// Returns `true` when neither 2D nor 3D batches hold any primitives.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.batch_2d.is_empty() && self.batch_3d.is_empty()
    }

    /// Clear both 2D and 3D collected batches.
    pub fn clear(&mut self) {
        self.batch_2d.clear();
        self.batch_3d.clear();
    }

    /// Select the batch corresponding to `is_2d`.
    #[must_use]
    pub fn batch(&self, is_2d: bool) -> &GizmoPrimitiveBatch {
        if is_2d { &self.batch_2d } else { &self.batch_3d }
    }

    /// Mutably select the batch corresponding to `is_2d`.
    pub fn batch_mut(&mut self, is_2d: bool) -> &mut GizmoPrimitiveBatch {
        if is_2d { &mut self.batch_2d } else { &mut self.batch_3d }
    }
}

impl Resource for GizmoRenderFrame {}

/// Crate-internal tagged batch entry keyed by logical gizmo group.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GroupedBatches {
    pub(crate) by_group: Vec<(GizmoGroup, GizmoPrimitiveBatch)>,
}

impl GroupedBatches {
    pub(crate) fn batch_mut(&mut self, group: GizmoGroup) -> &mut GizmoPrimitiveBatch {
        if let Some(idx) = self.by_group.iter().position(|(g, _)| *g == group) {
            return &mut self.by_group[idx].1;
        }
        self.by_group.push((group, GizmoPrimitiveBatch::default()));
        &mut self.by_group.last_mut().expect("just pushed").1
    }

    pub(crate) fn clear(&mut self) {
        for (_, batch) in &mut self.by_group {
            batch.clear();
        }
        self.by_group.retain(|(_, b)| !b.is_empty());
    }
}
