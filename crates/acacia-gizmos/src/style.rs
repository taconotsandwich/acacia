use acacia_core::Color;
use serde::{Deserialize, Serialize};

/// Depth testing behavior for gizmo primitives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum GizmoDepthMode {
    /// Occluded fragments are discarded normally by scene depth.
    #[default]
    DepthTested,
    /// Occluded fragments remain faintly visible with `dimmed_alpha` (`0..=1`).
    Occluded(f32),
    /// Drawn in overlay pass without scene depth testing.
    Overlay,
}

impl GizmoDepthMode {
    /// Default occluded pass transparency multiplier.
    pub const OCCLUDED_DEFAULT: Self = Self::Occluded(0.25);

    /// Binary/FFI numeric tag (`0 = DepthTested`, `1 = Occluded`, `2 = Overlay`).
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::DepthTested => 0,
            Self::Occluded(_) => 1,
            Self::Overlay => 2,
        }
    }

    /// Dimmed alpha multiplier when `Occluded`, or `1.0` otherwise.
    #[must_use]
    pub fn occluded_alpha(self) -> f32 {
        match self {
            Self::Occluded(alpha) => alpha.clamp(0.0, 1.0),
            Self::DepthTested | Self::Overlay => 1.0,
        }
    }

    /// Reconstruct from binary/FFI tag and occluded alpha.
    #[must_use]
    pub fn from_raw(tag: u8, occluded_alpha: f32) -> Option<Self> {
        if !occluded_alpha.is_finite() || occluded_alpha < 0.0 {
            return None;
        }
        match tag {
            0 => Some(Self::DepthTested),
            1 => Some(Self::Occluded(occluded_alpha.clamp(0.0, 1.0))),
            2 => Some(Self::Overlay),
            _ => None,
        }
    }
}

/// Stroke dash pattern for gizmo lines and outlines.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GizmoLineStyle {
    #[default]
    Solid = 0,
    Dashed = 1,
    Dotted = 2,
}

impl GizmoLineStyle {
    /// Decode from binary/FFI `u8` tag.
    #[must_use]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Solid),
            1 => Some(Self::Dashed),
            2 => Some(Self::Dotted),
            _ => None,
        }
    }
}

/// Corner join geometry hint for polylines.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GizmoLineJoin {
    #[default]
    Miter = 0,
    Bevel = 1,
    Round = 2,
}

impl GizmoLineJoin {
    /// Decode from binary/FFI `u8` tag.
    #[must_use]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Miter),
            1 => Some(Self::Bevel),
            2 => Some(Self::Round),
            _ => None,
        }
    }
}

/// Endpoint decoration placed on open lines and rays.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GizmoCap {
    #[default]
    None = 0,
    Arrow = 1,
    Dot = 2,
    Tick = 3,
    Diamond = 4,
}

impl GizmoCap {
    /// Decode from binary/FFI `u8` tag.
    #[must_use]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::None),
            1 => Some(Self::Arrow),
            2 => Some(Self::Dot),
            3 => Some(Self::Tick),
            4 => Some(Self::Diamond),
            _ => None,
        }
    }
}

/// Screen-space SDF marker glyph shape.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GizmoMarkerShape {
    #[default]
    Dot = 0,
    Ring = 1,
    Diamond = 2,
    Cross = 3,
    Square = 4,
    SquareOutline = 5,
}

impl GizmoMarkerShape {
    /// Decode from binary/FFI `u8` tag.
    #[must_use]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Dot),
            1 => Some(Self::Ring),
            2 => Some(Self::Diamond),
            3 => Some(Self::Cross),
            4 => Some(Self::Square),
            5 => Some(Self::SquareOutline),
            _ => None,
        }
    }
}

/// Logical category identifier used to filter and style gizmo groups.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GizmoGroup(pub u16);

impl GizmoGroup {
    pub const GENERAL: Self = Self(0);
    pub const PHYSICS: Self = Self(1);
    pub const NAVIGATION: Self = Self(2);
    pub const LIGHTING: Self = Self(3);
    pub const AUDIO: Self = Self(4);
    pub const TERRAIN: Self = Self(5);
    pub const ANIMATION: Self = Self(6);
    pub const CAMERAS: Self = Self(7);
    pub const PARTICLES: Self = Self(8);
    pub const UI: Self = Self(9);
    pub const GAMEPLAY: Self = Self(10);
    pub const EDITOR_HANDLES: Self = Self(11);
    pub const USER_START: Self = Self(100);
}

/// Hierarchical drawing style applied by `Gizmos2D` and `Gizmos3D`.
///
/// `color` multiplies each primitive's explicit color (defaulting to [`Color::WHITE`]
/// so un-scoped draws keep their exact color).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GizmoStyle {
    pub color: Color,
    pub line_width_px: f32,
    pub depth_mode: GizmoDepthMode,
    pub line_style: GizmoLineStyle,
    pub join: GizmoLineJoin,
    pub cap: GizmoCap,
    pub dash_period_px: f32,
    pub duration_secs: f32,
    pub group: GizmoGroup,
    pub layer_mask: u32,
}

impl GizmoStyle {
    /// Default single-frame, 1.5px solid depth-tested gizmo style.
    pub const DEFAULT: Self = Self {
        color: Color::WHITE,
        line_width_px: 1.5,
        depth_mode: GizmoDepthMode::DepthTested,
        line_style: GizmoLineStyle::Solid,
        join: GizmoLineJoin::Miter,
        cap: GizmoCap::None,
        dash_period_px: 12.0,
        duration_secs: 0.0,
        group: GizmoGroup::GENERAL,
        layer_mask: u32::MAX,
    };

    /// Return a copy with `color` tint replaced.
    #[must_use]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Return a copy with screen-space stroke width in logical pixels (`>= 0.25`).
    #[must_use]
    pub fn with_line_width(mut self, line_width_px: f32) -> Self {
        self.line_width_px = line_width_px.max(0.25);
        self
    }

    /// Return a copy with depth testing mode replaced.
    #[must_use]
    pub const fn with_depth_mode(mut self, depth_mode: GizmoDepthMode) -> Self {
        self.depth_mode = depth_mode;
        self
    }

    /// Return a copy with dash/dot pattern replaced.
    #[must_use]
    pub const fn with_line_style(mut self, line_style: GizmoLineStyle) -> Self {
        self.line_style = line_style;
        self
    }

    /// Return a copy with polyline join mode replaced.
    #[must_use]
    pub const fn with_join(mut self, join: GizmoLineJoin) -> Self {
        self.join = join;
        self
    }

    /// Return a copy with endpoint cap decoration replaced.
    #[must_use]
    pub const fn with_cap(mut self, cap: GizmoCap) -> Self {
        self.cap = cap;
        self
    }

    /// Return a copy with dash cycle period in logical pixels replaced.
    #[must_use]
    pub fn with_dash_period(mut self, dash_period_px: f32) -> Self {
        self.dash_period_px = dash_period_px.max(1.0);
        self
    }

    /// Return a copy with timed retention duration in seconds (`0` = current frame only).
    #[must_use]
    pub fn with_duration(mut self, duration_secs: f32) -> Self {
        self.duration_secs = duration_secs.max(0.0);
        self
    }

    /// Return a copy with logical filter group replaced.
    #[must_use]
    pub const fn with_group(mut self, group: GizmoGroup) -> Self {
        self.group = group;
        self
    }

    /// Return a copy with camera culling mask replaced.
    #[must_use]
    pub const fn with_layer_mask(mut self, layer_mask: u32) -> Self {
        self.layer_mask = layer_mask;
        self
    }

    /// Multiply this style's tint with a primitive's explicit color.
    #[must_use]
    pub fn resolve_color(&self, primitive_color: Color) -> Color {
        Color::new(
            primitive_color.r * self.color.r,
            primitive_color.g * self.color.g,
            primitive_color.b * self.color.b,
            primitive_color.a * self.color.a,
        )
    }
}

impl Default for GizmoStyle {
    fn default() -> Self {
        Self::DEFAULT
    }
}
