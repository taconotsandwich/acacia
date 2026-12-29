use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{
    GizmoMarkerShape, ShapeValidationError, ToolModifiers, ToolShape, check_finite, check_non_negative, check_non_zero,
};

fn default_snap() -> bool {
    true
}

fn default_free_move_size_px() -> f32 {
    10.0
}

fn default_free_move_shape() -> GizmoMarkerShape {
    GizmoMarkerShape::Diamond
}

/// Phase of a declarative tool handle interaction delivered to the active tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
#[serde(rename_all = "camelCase")]
pub enum ToolHandlePhase {
    Started = 0,
    Changed = 1,
    Ended = 2,
    Clicked = 3,
    Cancelled = 4,
}

/// A declarative handle kind and its geometry, carried inside [`ToolHandle`].
///
/// 2D kinds (`FreeMove2D`, `Radius2D`, `Bounds2D`, `Button2D`) draw and
/// interact only in 2D views and are ignored in 3D views; 3D kinds draw and
/// interact only in 3D views and are ignored in 2D views.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ToolHandleKind {
    Position {
        position: [f32; 3],
        rotation: [f32; 4],
    },
    Rotation {
        position: [f32; 3],
        rotation: [f32; 4],
    },
    Scale {
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    },
    AxisSlider {
        position: [f32; 3],
        direction: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "freeMove2D")]
    FreeMove2D {
        position: [f32; 2],
        #[serde(default = "default_free_move_size_px", rename = "sizePx")]
        size_px: f32,
        #[serde(default = "default_free_move_shape")]
        shape: GizmoMarkerShape,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "freeMove3D")]
    FreeMove3D {
        position: [f32; 3],
        #[serde(default = "default_free_move_size_px", rename = "sizePx")]
        size_px: f32,
        #[serde(default = "default_free_move_shape")]
        shape: GizmoMarkerShape,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "radius2D")]
    Radius2D {
        center: [f32; 2],
        radius: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "radius3D")]
    Radius3D {
        center: [f32; 3],
        radius: f32,
        axis: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    RotationDisc {
        center: [f32; 3],
        axis: [f32; 3],
        rotation: [f32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "bounds2D")]
    Bounds2D {
        min: [f32; 2],
        max: [f32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "bounds3D")]
    Bounds3D {
        min: [f32; 3],
        max: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "button2D")]
    Button2D {
        position: [f32; 2],
        #[serde(rename = "sizePx")]
        size_px: f32,
        #[serde(default)]
        shape: GizmoMarkerShape,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
    #[serde(rename = "button3D")]
    Button3D {
        position: [f32; 3],
        #[serde(rename = "sizePx")]
        size_px: f32,
        #[serde(default)]
        shape: GizmoMarkerShape,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[f32; 4]>,
    },
}

/// A declarative interactive handle emitted by an active tool during `OnDraw`.
///
/// The host draws the handle using the editor theme, hit-tests it, snaps drags
/// according to the editor's [`super::SnapSettings`] when `snap` is true, and
/// opens an undo operation scope named by `label` (falling back to the active
/// tool's display name when `label` is `None` or blank).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolHandle {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default = "default_snap")]
    pub snap: bool,
    pub spec: ToolHandleKind,
}

impl ToolHandle {
    /// Create a 3D translation triad handle.
    #[must_use]
    pub fn position(id: u64, position: [f32; 3], rotation: [f32; 4]) -> Self {
        Self::new(id, ToolHandleKind::Position { position, rotation })
    }

    /// Create a 3D rotation triad handle.
    #[must_use]
    pub fn rotation(id: u64, position: [f32; 3], rotation: [f32; 4]) -> Self {
        Self::new(id, ToolHandleKind::Rotation { position, rotation })
    }

    /// Create a 3D scale triad handle.
    #[must_use]
    pub fn scale(id: u64, position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> Self {
        Self::new(
            id,
            ToolHandleKind::Scale {
                position,
                rotation,
                scale,
            },
        )
    }

    /// Create a 3D single-axis linear slider handle.
    #[must_use]
    pub fn axis_slider(id: u64, position: [f32; 3], direction: [f32; 3]) -> Self {
        Self::new(
            id,
            ToolHandleKind::AxisSlider {
                position,
                direction,
                color: None,
            },
        )
    }

    /// Create a 2D free-move marker handle.
    #[must_use]
    pub fn free_move_2d(id: u64, position: [f32; 2]) -> Self {
        Self::new(
            id,
            ToolHandleKind::FreeMove2D {
                position,
                size_px: default_free_move_size_px(),
                shape: default_free_move_shape(),
                color: None,
            },
        )
    }

    /// Create a 3D free-move screen-plane marker handle.
    #[must_use]
    pub fn free_move_3d(id: u64, position: [f32; 3]) -> Self {
        Self::new(
            id,
            ToolHandleKind::FreeMove3D {
                position,
                size_px: default_free_move_size_px(),
                shape: default_free_move_shape(),
                color: None,
            },
        )
    }

    /// Create a 2D radial distance handle.
    #[must_use]
    pub fn radius_2d(id: u64, center: [f32; 2], radius: f32) -> Self {
        Self::new(
            id,
            ToolHandleKind::Radius2D {
                center,
                radius,
                color: None,
            },
        )
    }

    /// Create a 3D spherical radius handle along `axis`.
    #[must_use]
    pub fn radius_3d(id: u64, center: [f32; 3], radius: f32, axis: [f32; 3]) -> Self {
        Self::new(
            id,
            ToolHandleKind::Radius3D {
                center,
                radius,
                axis,
                color: None,
            },
        )
    }

    /// Create a 3D single-axis rotation disc handle.
    #[must_use]
    pub fn rotation_disc(id: u64, center: [f32; 3], axis: [f32; 3], rotation: [f32; 4]) -> Self {
        Self::new(
            id,
            ToolHandleKind::RotationDisc {
                center,
                axis,
                rotation,
                color: None,
            },
        )
    }

    /// Create a 2D axis-aligned bounds handle.
    #[must_use]
    pub fn bounds_2d(id: u64, min: [f32; 2], max: [f32; 2]) -> Self {
        Self::new(id, ToolHandleKind::Bounds2D { min, max, color: None })
    }

    /// Create a 3D axis-aligned bounds handle.
    #[must_use]
    pub fn bounds_3d(id: u64, min: [f32; 3], max: [f32; 3]) -> Self {
        Self::new(id, ToolHandleKind::Bounds3D { min, max, color: None })
    }

    /// Create a 2D clickable marker button handle.
    #[must_use]
    pub fn button_2d(id: u64, position: [f32; 2], size_px: f32, shape: GizmoMarkerShape) -> Self {
        Self::new(
            id,
            ToolHandleKind::Button2D {
                position,
                size_px,
                shape,
                color: None,
            },
        )
    }

    /// Create a 3D clickable marker button handle.
    #[must_use]
    pub fn button_3d(id: u64, position: [f32; 3], size_px: f32, shape: GizmoMarkerShape) -> Self {
        Self::new(
            id,
            ToolHandleKind::Button3D {
                position,
                size_px,
                shape,
                color: None,
            },
        )
    }

    fn new(id: u64, spec: ToolHandleKind) -> Self {
        Self {
            id,
            label: None,
            snap: true,
            spec,
        }
    }

    /// Set the undo step label recorded when dragging this handle completes.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Enable or disable editor snap settings for this handle.
    #[must_use]
    pub fn with_snap(mut self, snap: bool) -> Self {
        self.snap = snap;
        self
    }

    /// Override the idle color of a single-color handle.
    #[must_use]
    pub fn with_color(mut self, rgba: [f32; 4]) -> Self {
        match &mut self.spec {
            ToolHandleKind::AxisSlider { color, .. }
            | ToolHandleKind::FreeMove2D { color, .. }
            | ToolHandleKind::FreeMove3D { color, .. }
            | ToolHandleKind::Radius2D { color, .. }
            | ToolHandleKind::Radius3D { color, .. }
            | ToolHandleKind::RotationDisc { color, .. }
            | ToolHandleKind::Bounds2D { color, .. }
            | ToolHandleKind::Bounds3D { color, .. }
            | ToolHandleKind::Button2D { color, .. }
            | ToolHandleKind::Button3D { color, .. } => *color = Some(rgba),
            ToolHandleKind::Position { .. } | ToolHandleKind::Rotation { .. } | ToolHandleKind::Scale { .. } => {}
        }
        self
    }

    /// Override the marker size in logical pixels on marker-based handles.
    #[must_use]
    pub fn with_size_px(mut self, size: f32) -> Self {
        match &mut self.spec {
            ToolHandleKind::FreeMove2D { size_px, .. }
            | ToolHandleKind::FreeMove3D { size_px, .. }
            | ToolHandleKind::Button2D { size_px, .. }
            | ToolHandleKind::Button3D { size_px, .. } => *size_px = size,
            _ => {}
        }
        self
    }

    /// Override the marker glyph shape on marker-based handles.
    #[must_use]
    pub fn with_shape(mut self, marker: GizmoMarkerShape) -> Self {
        match &mut self.spec {
            ToolHandleKind::FreeMove2D { shape, .. }
            | ToolHandleKind::FreeMove3D { shape, .. }
            | ToolHandleKind::Button2D { shape, .. }
            | ToolHandleKind::Button3D { shape, .. } => *shape = marker,
            _ => {}
        }
        self
    }

    /// Whether this handle targets 2D views (`true`) or 3D views (`false`).
    #[must_use]
    pub const fn is_2d(&self) -> bool {
        matches!(
            self.spec,
            ToolHandleKind::FreeMove2D { .. }
                | ToolHandleKind::Radius2D { .. }
                | ToolHandleKind::Bounds2D { .. }
                | ToolHandleKind::Button2D { .. }
        )
    }

    /// Reject non-finite values, zero vectors/quaternions, negative sizes or
    /// radii, and inverted bounds.
    pub fn validate(&self) -> Result<(), ShapeValidationError> {
        let check_opt_color = |shape: &'static str, color: Option<[f32; 4]>| -> Result<(), ShapeValidationError> {
            if let Some(color) = color {
                check_finite(shape, "color", &color)?;
            }
            Ok(())
        };
        match self.spec {
            ToolHandleKind::Position { position, rotation } => {
                check_finite("position", "position", &position)?;
                check_non_zero("position", "rotation", &rotation)
            }
            ToolHandleKind::Rotation { position, rotation } => {
                check_finite("rotation", "position", &position)?;
                check_non_zero("rotation", "rotation", &rotation)
            }
            ToolHandleKind::Scale {
                position,
                rotation,
                scale,
            } => {
                check_finite("scale", "position", &position)?;
                check_non_zero("scale", "rotation", &rotation)?;
                check_finite("scale", "scale", &scale)
            }
            ToolHandleKind::AxisSlider {
                position,
                direction,
                color,
            } => {
                check_finite("axisSlider", "position", &position)?;
                check_non_zero("axisSlider", "direction", &direction)?;
                check_opt_color("axisSlider", color)
            }
            ToolHandleKind::FreeMove2D {
                position,
                size_px,
                color,
                ..
            } => {
                check_finite("freeMove2D", "position", &position)?;
                check_non_negative("freeMove2D", "sizePx", size_px)?;
                check_opt_color("freeMove2D", color)
            }
            ToolHandleKind::FreeMove3D {
                position,
                size_px,
                color,
                ..
            } => {
                check_finite("freeMove3D", "position", &position)?;
                check_non_negative("freeMove3D", "sizePx", size_px)?;
                check_opt_color("freeMove3D", color)
            }
            ToolHandleKind::Radius2D { center, radius, color } => {
                check_finite("radius2D", "center", &center)?;
                check_non_negative("radius2D", "radius", radius)?;
                check_opt_color("radius2D", color)
            }
            ToolHandleKind::Radius3D {
                center,
                radius,
                axis,
                color,
            } => {
                check_finite("radius3D", "center", &center)?;
                check_non_negative("radius3D", "radius", radius)?;
                check_non_zero("radius3D", "axis", &axis)?;
                check_opt_color("radius3D", color)
            }
            ToolHandleKind::RotationDisc {
                center,
                axis,
                rotation,
                color,
            } => {
                check_finite("rotationDisc", "center", &center)?;
                check_non_zero("rotationDisc", "axis", &axis)?;
                check_non_zero("rotationDisc", "rotation", &rotation)?;
                check_opt_color("rotationDisc", color)
            }
            ToolHandleKind::Bounds2D { min, max, color } => {
                check_finite("bounds2D", "min", &min)?;
                check_finite("bounds2D", "max", &max)?;
                if min[0] > max[0] || min[1] > max[1] {
                    return Err(ShapeValidationError::InvalidBounds { shape: "bounds2D" });
                }
                check_opt_color("bounds2D", color)
            }
            ToolHandleKind::Bounds3D { min, max, color } => {
                check_finite("bounds3D", "min", &min)?;
                check_finite("bounds3D", "max", &max)?;
                if min[0] > max[0] || min[1] > max[1] || min[2] > max[2] {
                    return Err(ShapeValidationError::InvalidBounds { shape: "bounds3D" });
                }
                check_opt_color("bounds3D", color)
            }
            ToolHandleKind::Button2D {
                position,
                size_px,
                color,
                ..
            } => {
                check_finite("button2D", "position", &position)?;
                check_non_negative("button2D", "sizePx", size_px)?;
                check_opt_color("button2D", color)
            }
            ToolHandleKind::Button3D {
                position,
                size_px,
                color,
                ..
            } => {
                check_finite("button3D", "position", &position)?;
                check_non_negative("button3D", "sizePx", size_px)?;
                check_opt_color("button3D", color)
            }
        }
    }
}

/// Validate every handle in a single draw call and reject duplicate ids.
pub fn validate_tool_handles(handles: &[ToolHandle]) -> Result<(), ShapeValidationError> {
    let mut seen = HashSet::with_capacity(handles.len());
    for handle in handles {
        if !seen.insert(handle.id) {
            return Err(ShapeValidationError::DuplicateHandleId { id: handle.id });
        }
        handle.validate()?;
    }
    Ok(())
}

/// Typed value carried by a [`ToolHandleEvent`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ToolHandleValue {
    #[serde(rename = "position2D")]
    Position2D {
        value: [f32; 2],
    },
    #[serde(rename = "position3D")]
    Position3D {
        value: [f32; 3],
    },
    Rotation {
        value: [f32; 4],
    },
    Scale {
        value: [f32; 3],
    },
    Scalar {
        value: f32,
    },
    #[serde(rename = "bounds2D")]
    Bounds2D {
        min: [f32; 2],
        max: [f32; 2],
    },
    #[serde(rename = "bounds3D")]
    Bounds3D {
        min: [f32; 3],
        max: [f32; 3],
    },
    Button,
}

/// Event delivered to the active tool when a declarative handle is dragged,
/// clicked or cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolHandleEvent {
    pub id: u64,
    pub phase: ToolHandlePhase,
    pub value: ToolHandleValue,
    #[serde(default)]
    pub modifiers: ToolModifiers,
}

/// Shapes and declarative handles emitted by one `OnDraw` call of an editor tool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolDrawOutput {
    #[serde(default)]
    pub shapes: Vec<ToolShape>,
    #[serde(default)]
    pub handles: Vec<ToolHandle>,
}
