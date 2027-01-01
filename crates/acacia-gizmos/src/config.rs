use std::collections::BTreeMap;

use acacia_ecs::Resource;
use serde::{Deserialize, Serialize};

use crate::style::{GizmoDepthMode, GizmoGroup, GizmoStyle};

/// Global and per-group gizmo visibility and style, the world resource
/// scripts read and change. The engine reads the [`GizmoConfigStore`] it
/// holds through [`GizmoConfigStore::of`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GizmoConfig {
    pub(crate) state: GizmoConfigStore,
}

impl GizmoConfig {
    /// Returns `true` when gizmos draw at all.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.state.is_enabled()
    }

    /// Turn every gizmo on or off.
    pub fn set_enabled(&mut self, enabled: bool) {
        crate::engine::apply_set_enabled(self, enabled);
    }

    /// Returns `true` when the gizmos of `group` draw.
    #[must_use]
    pub fn is_group_enabled(&self, group: GizmoGroup) -> bool {
        self.state.group(group).enabled
    }

    /// Turn the gizmos of `group` on or off.
    pub fn set_group_enabled(&mut self, group: GizmoGroup, enabled: bool) {
        crate::engine::apply_set_group_enabled(self, (group, enabled));
    }

    /// Scale the line width of `group` by `line_width_scale`, fade it to
    /// `opacity` and, with `depth_override`, draw it in that depth mode.
    ///
    /// # Errors
    ///
    /// Returns [`GizmoGroupStyleError`] when `line_width_scale` is not finite
    /// and positive, `opacity` is outside `0..=1`, or an occluded override's
    /// alpha is outside `0..=1`.
    pub fn set_group_style(
        &mut self,
        group: GizmoGroup,
        line_width_scale: f32,
        opacity: f32,
        depth_override: Option<GizmoDepthMode>,
    ) -> Result<(), GizmoGroupStyleError> {
        let style = crate::engine::check_set_group_style(self, group, line_width_scale, opacity, depth_override)?;
        crate::engine::apply_set_group_style(self, style);
        Ok(())
    }
}

impl Resource for GizmoConfig {}

/// Why a per-group gizmo style was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GizmoGroupStyleError {
    #[error("gizmo group line_width_scale must be finite and > 0")]
    InvalidLineWidthScale,
    #[error("gizmo group opacity must be in 0..=1")]
    InvalidOpacity,
    #[error("gizmo depth_override must be -1 or 0..=2")]
    InvalidDepthOverride,
    #[error("invalid gizmo depth_override tag or occluded_alpha")]
    InvalidDepthTagOrAlpha,
    #[error("gizmo depth_override out of range")]
    DepthOverrideOutOfRange,
}

/// Per-group visibility and visual override settings in [`GizmoConfigStore`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GizmoGroupConfig {
    pub enabled: bool,
    pub line_width_scale: f32,
    pub opacity: f32,
    pub depth_override: Option<GizmoDepthMode>,
}

impl Default for GizmoGroupConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            line_width_scale: 1.0,
            opacity: 1.0,
            depth_override: None,
        }
    }
}

/// Global and per-group configuration controlling gizmo visibility and
/// scaling: the engine-side state of [`GizmoConfig`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GizmoConfigStore {
    pub enabled: bool,
    pub global_line_width_scale: f32,
    pub groups: BTreeMap<GizmoGroup, GizmoGroupConfig>,
}

impl Default for GizmoConfigStore {
    fn default() -> Self {
        Self::new()
    }
}

impl GizmoConfigStore {
    /// Create a default configuration with all groups enabled at `1.0` scale.
    #[must_use]
    pub fn new() -> Self {
        Self {
            enabled: true,
            global_line_width_scale: 1.0,
            groups: BTreeMap::new(),
        }
    }

    /// The store behind `config`.
    #[must_use]
    pub fn of(config: &GizmoConfig) -> &Self {
        &config.state
    }

    /// The store behind `config`, to change.
    pub fn of_mut(config: &mut GizmoConfig) -> &mut Self {
        &mut config.state
    }

    /// Enable or disable all gizmo rendering globally.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Returns `true` when gizmo collection is globally active.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Read effective config for `group` (defaults to enabled at `1.0` scale).
    #[must_use]
    pub fn group(&self, group: GizmoGroup) -> GizmoGroupConfig {
        self.groups.get(&group).copied().unwrap_or_default()
    }

    /// Mutably access config for `group`, inserting default settings if absent.
    pub fn group_mut(&mut self, group: GizmoGroup) -> &mut GizmoGroupConfig {
        self.groups.entry(group).or_default()
    }

    /// Convenience helper to toggle a group's visibility.
    pub fn set_group_enabled(&mut self, group: GizmoGroup, enabled: bool) {
        self.group_mut(group).enabled = enabled;
    }

    /// Resolve `style` against global and per-group overrides, returning `None` when disabled.
    #[must_use]
    pub fn resolve(&self, mut style: GizmoStyle) -> Option<GizmoStyle> {
        if !self.enabled {
            return None;
        }
        let cfg = self.group(style.group);
        if !cfg.enabled || cfg.opacity <= 0.0 {
            return None;
        }
        let width_scale = (self.global_line_width_scale * cfg.line_width_scale).max(0.05);
        style.line_width_px = (style.line_width_px * width_scale).max(0.25);
        style.color = acacia_core::engine::color(
            style.color.r(),
            style.color.g(),
            style.color.b(),
            style.color.a() * (cfg.opacity.clamp(0.0, 1.0)),
        );
        if let Some(depth) = cfg.depth_override {
            style.depth_mode = depth;
        }
        Some(style)
    }
}
