//! Engine-facing state, rebuild hooks, wire conversions, and validated
//! `check_*` / `apply_*` writes for [`LineRenderer`] and [`TrailRenderer`].

use acacia_core::Color;
use acacia_ecs::WorldTransform3D;
use glam::Vec3;

use crate::line_renderer::LineRenderer;
use crate::ribbon::LineRibbon;
use crate::trail_renderer::{TrailPoint, TrailRenderer, TrailRingBuffer, TrailSamplingState};
use crate::types::{LineAlignment, TextureMode};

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

/// Validation failure for a [`LineRenderer`] or [`TrailRenderer`] write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LineWriteError {
    #[error("{0} must be finite and non-negative")]
    NonFiniteOrNegative(&'static str),
    #[error("{0} must be finite and in 0..=1")]
    ColorChannelOutOfRange(&'static str),
    #[error("{0} cannot be negative")]
    NegativeCount(&'static str),
    #[error("index out of bounds")]
    IndexOutOfBounds,
    #[error("position must be finite")]
    NonFinitePosition,
    #[error("invalid alignment value")]
    InvalidAlignment,
    #[error("invalid texture mode value")]
    InvalidTextureMode,
}

fn check_non_negative(value: f32, field: &'static str) -> Result<f32, LineWriteError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(LineWriteError::NonFiniteOrNegative(field))
    }
}

fn check_unit_color(color: Color, fields: [&'static str; 4]) -> Result<Color, LineWriteError> {
    for (channel, name) in [
        (color.r, fields[0]),
        (color.g, fields[1]),
        (color.b, fields[2]),
        (color.a, fields[3]),
    ] {
        if !channel.is_finite() || !(0.0..=1.0).contains(&channel) {
            return Err(LineWriteError::ColorChannelOutOfRange(name));
        }
    }
    Ok(color)
}

pub fn check_line_set_point_count(_current: &LineRenderer, count: i32) -> Result<usize, LineWriteError> {
    usize::try_from(count).map_err(|_| LineWriteError::NegativeCount("point count"))
}

pub fn apply_line_set_point_count(line: &mut LineRenderer, count: usize) {
    line.set_point_count(count);
}

pub fn check_line_set_position(
    current: &LineRenderer,
    index: i32,
    position: Vec3,
) -> Result<(usize, Vec3), LineWriteError> {
    if !position.is_finite() {
        return Err(LineWriteError::NonFinitePosition);
    }
    let idx = usize::try_from(index).map_err(|_| LineWriteError::IndexOutOfBounds)?;
    if idx >= current.points.len() {
        return Err(LineWriteError::IndexOutOfBounds);
    }
    Ok((idx, position))
}

pub fn apply_line_set_position(line: &mut LineRenderer, (index, position): (usize, Vec3)) {
    let _ = line.set_position(index, position);
}

pub fn check_line_set_positions(_current: &LineRenderer, positions: Vec<Vec3>) -> Result<Vec<Vec3>, LineWriteError> {
    if positions.iter().any(|p| !p.is_finite()) {
        return Err(LineWriteError::NonFinitePosition);
    }
    Ok(positions)
}

pub fn apply_line_set_positions(line: &mut LineRenderer, positions: Vec<Vec3>) {
    line.set_positions(&positions);
}

pub fn check_line_set_start_width(_current: &LineRenderer, width: f32) -> Result<f32, LineWriteError> {
    check_non_negative(width, "start_width")
}

pub fn apply_line_set_start_width(line: &mut LineRenderer, width: f32) {
    line.set_start_width(width);
}

pub fn check_line_set_end_width(_current: &LineRenderer, width: f32) -> Result<f32, LineWriteError> {
    check_non_negative(width, "end_width")
}

pub fn apply_line_set_end_width(line: &mut LineRenderer, width: f32) {
    line.set_end_width(width);
}

pub fn check_line_set_start_color(_current: &LineRenderer, color: Color) -> Result<Color, LineWriteError> {
    check_unit_color(
        color,
        ["start_color.r", "start_color.g", "start_color.b", "start_color.a"],
    )
}

pub fn apply_line_set_start_color(line: &mut LineRenderer, color: Color) {
    line.set_start_color(color);
}

pub fn check_line_set_end_color(_current: &LineRenderer, color: Color) -> Result<Color, LineWriteError> {
    check_unit_color(color, ["end_color.r", "end_color.g", "end_color.b", "end_color.a"])
}

pub fn apply_line_set_end_color(line: &mut LineRenderer, color: Color) {
    line.set_end_color(color);
}

pub fn check_line_set_corner_vertices(_current: &LineRenderer, count: i32) -> Result<u32, LineWriteError> {
    u32::try_from(count).map_err(|_| LineWriteError::NegativeCount("corner vertex count"))
}

pub fn apply_line_set_corner_vertices(line: &mut LineRenderer, count: u32) {
    line.set_corner_vertices(count);
}

pub fn check_line_set_end_cap_vertices(_current: &LineRenderer, count: i32) -> Result<u32, LineWriteError> {
    u32::try_from(count).map_err(|_| LineWriteError::NegativeCount("end cap vertex count"))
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

pub fn check_line_set_alignment(_current: &LineRenderer, raw: i32) -> Result<LineAlignment, LineWriteError> {
    line_alignment_from_i32(raw).ok_or(LineWriteError::InvalidAlignment)
}

pub fn apply_line_set_alignment(line: &mut LineRenderer, alignment: LineAlignment) {
    line.set_alignment(alignment);
}

pub fn check_line_set_texture_mode(_current: &LineRenderer, raw: i32) -> Result<TextureMode, LineWriteError> {
    texture_mode_from_i32(raw).ok_or(LineWriteError::InvalidTextureMode)
}

pub fn apply_line_set_texture_mode(line: &mut LineRenderer, mode: TextureMode) {
    line.set_texture_mode(mode);
}

pub fn check_trail_set_time(_current: &TrailRenderer, time: f32) -> Result<f32, LineWriteError> {
    check_non_negative(time, "time")
}

pub fn apply_trail_set_time(trail: &mut TrailRenderer, time: f32) {
    trail.set_time(time);
}

pub fn check_trail_set_min_vertex_distance(_current: &TrailRenderer, dist: f32) -> Result<f32, LineWriteError> {
    check_non_negative(dist, "min_vertex_distance")
}

pub fn apply_trail_set_min_vertex_distance(trail: &mut TrailRenderer, dist: f32) {
    trail.set_min_vertex_distance(dist);
}

pub fn check_trail_set_start_width(_current: &TrailRenderer, width: f32) -> Result<f32, LineWriteError> {
    check_non_negative(width, "start_width")
}

pub fn apply_trail_set_start_width(trail: &mut TrailRenderer, width: f32) {
    trail.set_start_width(width);
}

pub fn check_trail_set_end_width(_current: &TrailRenderer, width: f32) -> Result<f32, LineWriteError> {
    check_non_negative(width, "end_width")
}

pub fn apply_trail_set_end_width(trail: &mut TrailRenderer, width: f32) {
    trail.set_end_width(width);
}

pub fn check_trail_set_start_color(_current: &TrailRenderer, color: Color) -> Result<Color, LineWriteError> {
    check_unit_color(
        color,
        ["start_color.r", "start_color.g", "start_color.b", "start_color.a"],
    )
}

pub fn apply_trail_set_start_color(trail: &mut TrailRenderer, color: Color) {
    trail.set_start_color(color);
}

pub fn check_trail_set_end_color(_current: &TrailRenderer, color: Color) -> Result<Color, LineWriteError> {
    check_unit_color(color, ["end_color.r", "end_color.g", "end_color.b", "end_color.a"])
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

pub fn check_trail_set_corner_vertices(_current: &TrailRenderer, count: i32) -> Result<u32, LineWriteError> {
    u32::try_from(count).map_err(|_| LineWriteError::NegativeCount("corner vertex count"))
}

pub fn apply_trail_set_corner_vertices(trail: &mut TrailRenderer, count: u32) {
    trail.set_corner_vertices(count);
}

pub fn check_trail_set_end_cap_vertices(_current: &TrailRenderer, count: i32) -> Result<u32, LineWriteError> {
    u32::try_from(count).map_err(|_| LineWriteError::NegativeCount("end cap vertex count"))
}

pub fn apply_trail_set_end_cap_vertices(trail: &mut TrailRenderer, count: u32) {
    trail.set_end_cap_vertices(count);
}

pub fn check_trail_set_alignment(_current: &TrailRenderer, raw: i32) -> Result<LineAlignment, LineWriteError> {
    line_alignment_from_i32(raw).ok_or(LineWriteError::InvalidAlignment)
}

pub fn apply_trail_set_alignment(trail: &mut TrailRenderer, alignment: LineAlignment) {
    trail.set_alignment(alignment);
}

pub fn check_trail_set_texture_mode(_current: &TrailRenderer, raw: i32) -> Result<TextureMode, LineWriteError> {
    texture_mode_from_i32(raw).ok_or(LineWriteError::InvalidTextureMode)
}

pub fn apply_trail_set_texture_mode(trail: &mut TrailRenderer, mode: TextureMode) {
    trail.set_texture_mode(mode);
}

pub fn apply_trail_clear(trail: &mut TrailRenderer, (): ()) {
    trail.clear();
}
