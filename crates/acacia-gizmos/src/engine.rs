//! Engine-facing gizmo collection, binary tag conversion, and validated config
//! writes that sit outside the game script API.

use acacia_app::RenderLayerMask;
use acacia_core::Color;

use crate::config::{GizmoConfig, GizmoConfigStore, GizmoGroupStyleError};
use crate::gizmos2d::Gizmos2D;
use crate::gizmos3d::Gizmos3D;
use crate::retained::{GizmoRenderer2D, GizmoRenderer3D, RetainedGizmo2D, RetainedGizmo3D};
use crate::stream::GizmoPrimitiveBatch;
use crate::style::{GizmoDepthMode, GizmoGroup};

/// Collect immediate and active timed 2D gizmo primitives into `out`, filtered by `config`.
pub fn collect_gizmos_2d(gizmos: &Gizmos2D, config: &GizmoConfigStore, out: &mut GizmoPrimitiveBatch) {
    gizmos.recorder.collect_into(config, out);
}

/// Advance timed 2D gizmo timers by `delta_secs` and clear single-frame immediate buffers.
pub fn tick_and_clear_gizmos_2d(gizmos: &mut Gizmos2D, delta_secs: f32) {
    gizmos.recorder.tick_and_clear_immediate(delta_secs);
}

/// Collect immediate and active timed 3D gizmo primitives into `out`, filtered by `config`.
pub fn collect_gizmos_3d(gizmos: &Gizmos3D, config: &GizmoConfigStore, out: &mut GizmoPrimitiveBatch) {
    gizmos.recorder.collect_into(config, out);
}

/// Advance timed 3D gizmo timers by `delta_secs` and clear single-frame immediate buffers.
pub fn tick_and_clear_gizmos_3d(gizmos: &mut Gizmos3D, delta_secs: f32) {
    gizmos.recorder.tick_and_clear_immediate(delta_secs);
}

/// Binary/FFI numeric tag (`0 = DepthTested`, `1 = Occluded`, `2 = Overlay`).
#[must_use]
pub const fn depth_mode_tag(mode: GizmoDepthMode) -> u8 {
    match mode {
        GizmoDepthMode::DepthTested => 0,
        GizmoDepthMode::Occluded(_) => 1,
        GizmoDepthMode::Overlay => 2,
    }
}

/// Dimmed alpha multiplier when `Occluded`, or `1.0` otherwise.
#[must_use]
pub fn depth_mode_occluded_alpha(mode: GizmoDepthMode) -> f32 {
    match mode {
        GizmoDepthMode::Occluded(alpha) => alpha.clamp(0.0, 1.0),
        GizmoDepthMode::DepthTested | GizmoDepthMode::Overlay => 1.0,
    }
}

/// Reconstruct a [`GizmoDepthMode`] from a binary/FFI tag and the occluded
/// alpha, which only `1 = Occluded` reads and which then lies in `0..=1`.
#[must_use]
pub fn depth_mode_from_raw(tag: u8, occluded_alpha: f32) -> Option<GizmoDepthMode> {
    match tag {
        0 => Some(GizmoDepthMode::DepthTested),
        1 if (0.0..=1.0).contains(&occluded_alpha) => Some(GizmoDepthMode::Occluded(occluded_alpha)),
        2 => Some(GizmoDepthMode::Overlay),
        _ => None,
    }
}

/// Validated per-group style update for [`GizmoConfig`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValidatedGroupStyle {
    pub group: GizmoGroup,
    pub line_width_scale: f32,
    pub opacity: f32,
    pub depth_override: Option<GizmoDepthMode>,
}

/// Validate a per-group style update against `current`.
pub fn check_set_group_style(
    _current: &GizmoConfig,
    group: GizmoGroup,
    line_width_scale: f32,
    opacity: f32,
    depth_override: Option<GizmoDepthMode>,
) -> Result<ValidatedGroupStyle, GizmoGroupStyleError> {
    if !line_width_scale.is_finite() || line_width_scale <= 0.0 {
        return Err(GizmoGroupStyleError::InvalidLineWidthScale);
    }
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(GizmoGroupStyleError::InvalidOpacity);
    }
    if let Some(GizmoDepthMode::Occluded(alpha)) = depth_override
        && !(0.0..=1.0).contains(&alpha)
    {
        return Err(GizmoGroupStyleError::InvalidOccludedAlpha);
    }
    Ok(ValidatedGroupStyle {
        group,
        line_width_scale,
        opacity,
        depth_override,
    })
}

/// Apply a validated per-group style update to [`GizmoConfig`].
pub fn apply_set_group_style(config: &mut GizmoConfig, style: ValidatedGroupStyle) {
    let entry = config.state.group_mut(style.group);
    entry.line_width_scale = style.line_width_scale;
    entry.opacity = style.opacity;
    entry.depth_override = style.depth_override;
}

/// Apply a global gizmo enabled toggle to [`GizmoConfig`].
pub fn apply_set_enabled(config: &mut GizmoConfig, enabled: bool) {
    config.state.set_enabled(enabled);
}

/// Apply a per-group gizmo enabled toggle to [`GizmoConfig`].
pub fn apply_set_group_enabled(config: &mut GizmoConfig, (group, enabled): (GizmoGroup, bool)) {
    config.state.set_group_enabled(group, enabled);
}

/// Replace what a [`GizmoRenderer2D`] draws.
pub fn apply_set_renderer_gizmo_2d(renderer: &mut GizmoRenderer2D, gizmo: RetainedGizmo2D) {
    renderer.gizmo = gizmo;
}

/// Replace the tint, group and layers of a [`GizmoRenderer2D`], keeping its
/// gizmo.
pub fn apply_set_renderer_style_2d(
    renderer: &mut GizmoRenderer2D,
    (tint, group, layer_mask): (Color, GizmoGroup, RenderLayerMask),
) {
    renderer.set_tint(tint);
    renderer.set_group(group);
    renderer.set_layer_mask(layer_mask);
}

/// Replace what a [`GizmoRenderer3D`] draws.
pub fn apply_set_renderer_gizmo_3d(renderer: &mut GizmoRenderer3D, gizmo: RetainedGizmo3D) {
    renderer.gizmo = gizmo;
}

/// Replace the tint, group and layers of a [`GizmoRenderer3D`], keeping its
/// gizmo.
pub fn apply_set_renderer_style_3d(
    renderer: &mut GizmoRenderer3D,
    (tint, group, layer_mask): (Color, GizmoGroup, RenderLayerMask),
) {
    renderer.set_tint(tint);
    renderer.set_group(group);
    renderer.set_layer_mask(layer_mask);
}
