//! Engine-facing state, rebuild hooks, wire conversions, and validated
//! `check_*` / `apply_*` writes for [`LineRenderer`] and [`TrailRenderer`].

use acacia_core::Color;
use acacia_ecs::WorldTransform3D;
use glam::Vec3;

use crate::line_renderer::LineRenderer;
use crate::ribbon::LineRibbon;
use crate::trail_renderer::{TrailPoint, TrailRenderer, TrailRingBuffer, TrailSamplingState};
use crate::types::{LineAlignment, LineRendererError, TextureMode};

/// Engine-only ribbon and dirty-tracking state for [`LineRenderer`].
#[derive(Debug, Clone)]
pub struct LineRendererState {
    pub dirty: bool,
    pub ribbon: LineRibbon,
}

impl Default for LineRendererState {
    fn default() -> Self {
        Self {
            dirty: true,
            ribbon: LineRibbon::default(),
        }
    }
}

impl LineRendererState {
    pub fn of(line: &LineRenderer) -> &Self {
        &line.state
    }

    pub fn of_mut(line: &mut LineRenderer) -> &mut Self {
        &mut line.state
    }
}

/// Engine-only sampling, ring-buffer, and ribbon state for [`TrailRenderer`].
#[derive(Debug, Clone, Default)]
pub struct TrailRendererState {
    pub(crate) partial_point: Option<TrailPoint>,
    pub(crate) ring_buffer: TrailRingBuffer,
    pub ribbon: LineRibbon,
    pub sampling: TrailSamplingState,
}

impl TrailRendererState {
    pub fn of(trail: &TrailRenderer) -> &Self {
        &trail.state
    }

    pub fn of_mut(trail: &mut TrailRenderer) -> &mut Self {
        &mut trail.state
    }
}

/// Convert an FFI integer into a [`LineAlignment`].
pub const fn line_alignment_from_i32(v: i32) -> Option<LineAlignment> {
    match v {
        0 => Some(LineAlignment::View),
        1 => Some(LineAlignment::TransformZ),
        _ => None,
    }
}

/// Convert an FFI integer into a [`TextureMode`].
pub const fn texture_mode_from_i32(v: i32) -> Option<TextureMode> {
    match v {
        0 => Some(TextureMode::Stretch),
        1 => Some(TextureMode::Tile),
        2 => Some(TextureMode::DistributePerSegment),
        _ => None,
    }
}

/// Rebuild a [`LineRenderer`]'s ribbon when dirty or its transform/shape changed.
pub fn rebuild_line_ribbon(line: &mut LineRenderer, transform: Option<&WorldTransform3D>) -> bool {
    line.rebuild_ribbon(transform)
}

/// Record the current world position on a [`TrailRenderer`].
pub fn record_trail_position(trail: &mut TrailRenderer, position: Vec3, current_time: f32) -> bool {
    trail.record_position(position, current_time)
}

/// Rebuild a [`TrailRenderer`]'s ribbon from its recorded points.
pub fn rebuild_trail_ribbon(trail: &mut TrailRenderer, transform_z_axis: Vec3) -> bool {
    trail.rebuild_ribbon(transform_z_axis)
}

/// The place of `error` in C# `LineRendererError`.
pub const fn line_renderer_error_code(error: LineRendererError) -> u8 {
    match error {
        LineRendererError::InvalidWidth => 0,
        LineRendererError::InvalidTime => 1,
        LineRendererError::InvalidVertexDistance => 2,
        LineRendererError::InvalidColor => 3,
        LineRendererError::NonFinitePosition { .. } => 4,
        LineRendererError::PointOutOfBounds { .. } => 5,
    }
}

fn check_non_negative(value: f32, refused: LineRendererError) -> Result<f32, LineRendererError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(refused)
    }
}

fn check_finite(index: usize, position: Vec3) -> Result<(), LineRendererError> {
    if position.is_finite() {
        Ok(())
    } else {
        Err(LineRendererError::NonFinitePosition { index })
    }
}

/// The color of a ribbon end from its channels.
pub fn check_line_color(r: f32, g: f32, b: f32, a: f32) -> Result<Color, LineRendererError> {
    Color::try_new(r, g, b, a).ok_or(LineRendererError::InvalidColor)
}

pub fn apply_line_set_point_count(line: &mut LineRenderer, count: usize) {
    line.set_point_count(count);
}

pub fn check_line_set_position(
    current: &LineRenderer,
    index: usize,
    position: Vec3,
) -> Result<(usize, Vec3), LineRendererError> {
    let point_count = current.points.len();
    if index >= point_count {
        return Err(LineRendererError::PointOutOfBounds { index, point_count });
    }
    check_finite(index, position)?;
    Ok((index, position))
}

pub fn apply_line_set_position(line: &mut LineRenderer, (index, position): (usize, Vec3)) {
    line.store_position(index, position);
}

pub fn check_line_set_positions(_current: &LineRenderer, positions: Vec<Vec3>) -> Result<Vec<Vec3>, LineRendererError> {
    check_line_positions(&positions)?;
    Ok(positions)
}

pub(crate) fn check_line_positions(positions: &[Vec3]) -> Result<(), LineRendererError> {
    positions
        .iter()
        .enumerate()
        .try_for_each(|(index, position)| check_finite(index, *position))
}

pub fn apply_line_set_positions(line: &mut LineRenderer, positions: Vec<Vec3>) {
    line.store_positions(positions);
}

pub fn check_line_set_start_width(_current: &LineRenderer, width: f32) -> Result<f32, LineRendererError> {
    check_non_negative(width, LineRendererError::InvalidWidth)
}

pub fn apply_line_set_start_width(line: &mut LineRenderer, width: f32) {
    line.store_start_width(width);
}

pub fn check_line_set_end_width(_current: &LineRenderer, width: f32) -> Result<f32, LineRendererError> {
    check_non_negative(width, LineRendererError::InvalidWidth)
}

pub fn apply_line_set_end_width(line: &mut LineRenderer, width: f32) {
    line.store_end_width(width);
}

pub fn apply_line_set_start_color(line: &mut LineRenderer, color: Color) {
    line.set_start_color(color);
}

pub fn apply_line_set_end_color(line: &mut LineRenderer, color: Color) {
    line.set_end_color(color);
}

pub fn apply_line_set_corner_vertices(line: &mut LineRenderer, count: u32) {
    line.set_corner_vertices(count);
}

pub fn apply_line_set_end_cap_vertices(line: &mut LineRenderer, count: u32) {
    line.set_end_cap_vertices(count);
}

pub fn apply_line_set_use_world_space(line: &mut LineRenderer, use_world: bool) {
    line.set_use_world_space(use_world);
}

pub fn apply_line_set_loop_line(line: &mut LineRenderer, loop_line: bool) {
    line.set_loop_line(loop_line);
}

pub fn apply_line_set_alignment(line: &mut LineRenderer, alignment: LineAlignment) {
    line.set_alignment(alignment);
}

pub fn apply_line_set_texture_mode(line: &mut LineRenderer, mode: TextureMode) {
    line.set_texture_mode(mode);
}

pub fn check_trail_set_time(_current: &TrailRenderer, time: f32) -> Result<f32, LineRendererError> {
    check_non_negative(time, LineRendererError::InvalidTime)
}

pub fn apply_trail_set_time(trail: &mut TrailRenderer, time: f32) {
    trail.store_time(time);
}

pub fn check_trail_set_min_vertex_distance(_current: &TrailRenderer, dist: f32) -> Result<f32, LineRendererError> {
    check_non_negative(dist, LineRendererError::InvalidVertexDistance)
}

pub fn apply_trail_set_min_vertex_distance(trail: &mut TrailRenderer, dist: f32) {
    trail.store_min_vertex_distance(dist);
}

pub fn check_trail_set_start_width(_current: &TrailRenderer, width: f32) -> Result<f32, LineRendererError> {
    check_non_negative(width, LineRendererError::InvalidWidth)
}

pub fn apply_trail_set_start_width(trail: &mut TrailRenderer, width: f32) {
    trail.store_start_width(width);
}

pub fn check_trail_set_end_width(_current: &TrailRenderer, width: f32) -> Result<f32, LineRendererError> {
    check_non_negative(width, LineRendererError::InvalidWidth)
}

pub fn apply_trail_set_end_width(trail: &mut TrailRenderer, width: f32) {
    trail.store_end_width(width);
}

pub fn apply_trail_set_start_color(trail: &mut TrailRenderer, color: Color) {
    trail.set_start_color(color);
}

pub fn apply_trail_set_end_color(trail: &mut TrailRenderer, color: Color) {
    trail.set_end_color(color);
}

pub fn apply_trail_set_autodestruct(trail: &mut TrailRenderer, autodestruct: bool) {
    trail.set_autodestruct(autodestruct);
}

pub fn apply_trail_set_emitting(trail: &mut TrailRenderer, emitting: bool) {
    trail.set_emitting(emitting);
}

pub fn apply_trail_set_corner_vertices(trail: &mut TrailRenderer, count: u32) {
    trail.set_corner_vertices(count);
}

pub fn apply_trail_set_end_cap_vertices(trail: &mut TrailRenderer, count: u32) {
    trail.set_end_cap_vertices(count);
}

pub fn apply_trail_set_alignment(trail: &mut TrailRenderer, alignment: LineAlignment) {
    trail.set_alignment(alignment);
}

pub fn apply_trail_set_texture_mode(trail: &mut TrailRenderer, mode: TextureMode) {
    trail.set_texture_mode(mode);
}

pub fn apply_trail_clear(trail: &mut TrailRenderer, (): ()) {
    trail.clear();
}
