//! The viewport's tokens: the axis and canvas colors, the sizes and
//! opacities of gizmos, guides, tools and grids in logical pixels, and the
//! `ViewportPalette` every viewport drawer takes its colors from.

use crate::{ACCENT, DIM_TEXT, ERROR_TEXT, FAINT_TEXT, INFO_TEXT, OK_TEXT, Rgba8, TEXT, WARN_TEXT};

/// Declares each viewport color token once, as a constant, as a row of
/// `VIEWPORT_COLOR_TOKENS` and as a custom property of `VIEWPORT_THEME_CSS`.
macro_rules! viewport_colors {
    ($(($konst:ident, $name:literal, $red:literal, $green:literal, $blue:literal, $hex:literal)),* $(,)?) => {
        $(pub const $konst: Rgba8 = Rgba8::new($red, $green, $blue, 0xff);)*

        /// Each viewport color token paired with its style name.
        pub const VIEWPORT_COLOR_TOKENS: [(&str, Rgba8); 4] = [$(($name, $konst)),*];

        /// The viewport color tokens as CSS custom properties on `html, body`.
        pub const VIEWPORT_THEME_CSS: &str = concat!("html, body {\n", $("    --", $name, ": ", $hex, ";\n",)* "}\n");
    };
}

viewport_colors!(
    (AXIS_X, "axis-x", 0xff, 0x6b, 0x6b, "#ff6b6b"),
    (AXIS_Y, "axis-y", 0x7b, 0xd8, 0x8f, "#7bd88f"),
    (AXIS_Z, "axis-z", 0x6c, 0xb6, 0xff, "#6cb6ff"),
    (CANVAS_BG, "bg-canvas", 0x11, 0x12, 0x18, "#111218"),
);

/// Length of the 3D transform gizmo's axes.
pub const GIZMO_3D_LENGTH_PX: f32 = 96.0;
/// Length of the 2D transform gizmo's axes.
pub const GIZMO_2D_LENGTH_PX: f32 = 84.0;
/// Width of the gizmo's axis lines and rotate rings.
pub const GIZMO_LINE_WIDTH_PX: f32 = 2.0;
/// Width a hovered or dragged part's lines gain.
pub const GIZMO_ACTIVE_HOVER_WIDTH_DELTA_PX: f32 = 1.0;
/// Arrow head length as a fraction of the gizmo length.
pub const GIZMO_ARROW_HEAD_FRACTION: f32 = 0.16;
/// Scale cube size as a fraction of the gizmo length.
pub const GIZMO_SCALE_CUBE_FRACTION: f32 = 0.10;
/// Plane handles: fill and outline opacity of the normal axis's color, and
/// the outline width.
pub const GIZMO_PLANE_FILL_ALPHA: f32 = 0.22;
pub const GIZMO_PLANE_OUTLINE_ALPHA: f32 = 0.9;
pub const GIZMO_PLANE_OUTLINE_WIDTH_PX: f32 = 1.5;
/// How far a hovered part's color moves toward white, mixed in oklab.
pub const GIZMO_HOVER_WHITE_MIX: f32 = 0.35;
/// Opacity of `--text-3` on a locked part.
pub const GIZMO_LOCKED_ALPHA: f32 = 0.55;
/// The screen ring: `--text-2` at this opacity, and its width.
pub const GIZMO_SCREEN_RING_ALPHA: f32 = 0.85;
pub const GIZMO_SCREEN_RING_WIDTH_PX: f32 = 1.5;
/// Opacity of `--text` on the uniform-scale cube.
pub const GIZMO_UNIFORM_CUBE_ALPHA: f32 = 0.95;
/// Opacity of `--text` on the drag ghost and on the dashed drag guide, and
/// the guide's dash and gap length.
pub const GIZMO_DRAG_GHOST_ALPHA: f32 = 0.28;
pub const GIZMO_DRAG_GUIDE_ALPHA: f32 = 0.65;
pub const GIZMO_DRAG_GUIDE_DASH_PX: f32 = 4.0;
/// Opacity of the accent on the rotate delta sector's fill.
pub const GIZMO_DELTA_SECTOR_ALPHA: f32 = 0.22;
/// The rect tool: accent opacity of its border and corner markers, the
/// border width, and the marker size in the 3D and 2D views.
pub const GIZMO_RECT_BORDER_ALPHA: f32 = 0.95;
pub const GIZMO_RECT_BORDER_WIDTH_PX: f32 = 1.5;
pub const GIZMO_RECT_MARKER_3D_PX: f32 = 8.0;
pub const GIZMO_RECT_MARKER_2D_PX: f32 = 7.0;

/// Width of the selection outline of meshes and sprites, and of UI elements.
pub const SELECTION_OUTLINE_WIDTH_PX: f32 = 1.0;
pub const UI_SELECTION_OUTLINE_WIDTH_PX: f32 = 2.0;
/// Camera, light, probe and canvas guides: `--text-2` at this opacity when
/// not selected, and their line width.
pub const GUIDE_ALPHA: f32 = 0.75;
pub const GUIDE_WIDTH_PX: f32 = 1.0;
/// Spatial audio: `--info` opacity of the inner and outer shapes.
pub const AUDIO_INNER_ALPHA: f32 = 0.9;
pub const AUDIO_OUTER_ALPHA: f32 = 0.45;
/// Zones: accent opacity of the dashed falloff, and the handle size.
pub const ZONE_FALLOFF_ALPHA: f32 = 0.45;
pub const ZONE_HANDLE_SIZE_PX: f32 = 8.0;
/// Paint tools: the paint cursor's accent opacity, the erase cursor's
/// `--danger` opacity, and the ghost's opacity.
pub const TOOL_PAINT_ALPHA: f32 = 0.65;
pub const TOOL_ERASE_ALPHA: f32 = 0.8;
pub const TOOL_GHOST_ALPHA: f32 = 0.3;
/// Terrain 2D shape points: the point squares and the tangent discs.
pub const TERRAIN_POINT_SIZE_PX: f32 = 8.0;
pub const TERRAIN_TANGENT_DISC_SIZE_PX: f32 = 6.0;
/// The default size of a script gizmo point.
pub const SCRIPT_GIZMO_POINT_SIZE_PX: f32 = 7.0;
/// Tween motion paths: the path's line width, the key discs, the ring
/// around the selected key and the playhead disc, as diameters.
pub const TWEEN_PATH_WIDTH_PX: f32 = 1.5;
pub const TWEEN_KEY_SIZE_PX: f32 = 7.0;
pub const TWEEN_KEY_RING_SIZE_PX: f32 = 10.0;
pub const TWEEN_KEY_RING_WIDTH_PX: f32 = 1.5;
pub const TWEEN_PLAYHEAD_SIZE_PX: f32 = 9.0;

/// Spacing of the 2D grid's minor lines, before the 1, 2, 5 step ladder.
pub const GRID_2D_SPACING_PX: f32 = 48.0;
/// Opacity of `--text` on minor lines, on the 2D grid's major lines (every
/// tenth) and on the axis lines.
pub const GRID_MINOR_ALPHA: f32 = 0.06;
pub const GRID_2D_MAJOR_ALPHA: f32 = 0.12;
pub const GRID_AXIS_ALPHA: f32 = 0.75;
/// Outer fraction of the 3D grid's half-extent over which it fades to the
/// canvas.
pub const GRID_3D_FADE_OUTER_FRACTION: f32 = 0.40;

/// The colors every viewport drawer uses: gizmos, selection outlines,
/// guides, package overlays, tools and grids.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ViewportPalette {
    pub axis_x: Rgba8,
    pub axis_y: Rgba8,
    pub axis_z: Rgba8,
    pub text: Rgba8,
    pub text_2: Rgba8,
    pub text_3: Rgba8,
    pub accent: Rgba8,
    pub ok: Rgba8,
    pub warn: Rgba8,
    pub danger: Rgba8,
    pub info: Rgba8,
    pub bg_canvas: Rgba8,
}

impl ViewportPalette {
    /// The palette of the editor theme's tokens.
    pub const fn from_theme() -> Self {
        Self {
            axis_x: AXIS_X,
            axis_y: AXIS_Y,
            axis_z: AXIS_Z,
            text: TEXT,
            text_2: DIM_TEXT,
            text_3: FAINT_TEXT,
            accent: ACCENT,
            ok: OK_TEXT,
            warn: WARN_TEXT,
            danger: ERROR_TEXT,
            info: INFO_TEXT,
            bg_canvas: CANVAS_BG,
        }
    }

    /// The X, Y and Z axis colors, in that order.
    pub const fn axes(&self) -> [Rgba8; 3] {
        [self.axis_x, self.axis_y, self.axis_z]
    }

    /// The color of a camera, light, probe or canvas guide: the accent when
    /// its entity is selected, otherwise `--text-2` at `GUIDE_ALPHA`.
    pub fn guide(&self, selected: bool) -> Rgba8 {
        if selected {
            self.accent
        } else {
            with_alpha(self.text_2, GUIDE_ALPHA)
        }
    }
}

/// `color` with its opacity set to `alpha`, clamped to `0..=1`.
pub fn with_alpha(color: Rgba8, alpha: f32) -> Rgba8 {
    Rgba8::new(
        color.red,
        color.green,
        color.blue,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// `color` as `[red, green, blue, alpha]` bytes.
pub const fn rgba_u8(color: Rgba8) -> [u8; 4] {
    [color.red, color.green, color.blue, color.alpha]
}

/// `color` as `[red, green, blue, alpha]` sRGB channels in `0..=1`.
pub fn rgba_f32(color: Rgba8) -> [f32; 4] {
    rgba_u8(color).map(|channel| f32::from(channel) / 255.0)
}

#[cfg(test)]
#[path = "tests/viewport/mod.rs"]
mod tests;
