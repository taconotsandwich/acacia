use std::collections::BTreeMap;

use acacia_ecs::Resource;
use serde::{Deserialize, Serialize};

use crate::style::{GizmoDepthMode, GizmoGroup, GizmoStyle};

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

/// Global and per-group configuration controlling gizmo visibility and scaling.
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
        style.color.a *= cfg.opacity.clamp(0.0, 1.0);
        if let Some(depth) = cfg.depth_override {
            style.depth_mode = depth;
        }
        Some(style)
    }
}

impl Resource for GizmoConfigStore {}
