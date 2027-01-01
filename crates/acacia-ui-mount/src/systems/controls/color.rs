//! `<input type=color>` (HTML §4.10.5.1.14).
//!
//! Its value is a colour serialized as HTML says for the element's `alpha`
//! and `colorspace` attributes: lowercase `#rrggbb` by default,
//! `color(srgb …)` once `alpha` is set, and `color(display-p3 …)` in the
//! `display-p3` colour space. Whatever is written to it is read as a CSS
//! colour and serialized again, and what does not parse becomes opaque black.
//! Its face shows the colour as its `::color-swatch`. Its picker edits the
//! colour as hue, saturation and value, with an alpha strip when `alpha` is
//! set.
//!
//! Where HTML leaves a choice open this follows what Safari ships: numbers in
//! a `color()` value keep at most six significant digits, and a colour
//! outside the element's colour space is clipped into it.

use acacia_core::{Color, Entity, Rect};
use acacia_ecs::World;
use acacia_ui_style::{BorderStyle, LengthPercentage, Sides, WideColor, parse_wide_color};

use super::parts::ControlPartBox;
use super::picker::{self, PickerSection};
use super::{ControlKind, control_kind};
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;

/// The attribute a color input holds its value in.
pub const VALUE: &str = "value";
/// The boolean attribute that lets a color input's value carry alpha.
pub const ALPHA: &str = "alpha";
/// The enumerated attribute that picks a color input's colour space.
pub const COLORSPACE: &str = "colorspace";

/// The swatch border a color input draws when no `::color-swatch` rule
/// says otherwise.
const SWATCH_BORDER: Color = Color::new(0.467, 0.467, 0.467, 1.0);

/// How a color input serializes its value: whether it keeps alpha, and
/// whether its colour space is `display-p3` rather than `limited-srgb`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorWellMode {
    pub alpha: bool,
    pub display_p3: bool,
}

impl ColorWellMode {
    /// What `input`'s attributes say. `alpha` is a boolean attribute, so it
    /// is set by being there; `colorspace` is `limited-srgb` when missing or
    /// invalid.
    pub fn of(view: UITreeView<'_, '_>, input: Entity) -> Self {
        Self {
            alpha: view.value(input, ALPHA).is_some_and(|value| value != "false"),
            display_p3: view
                .value(input, COLORSPACE)
                .is_some_and(|value| value.eq_ignore_ascii_case("display-p3")),
        }
    }
}

/// A colour as a color input holds it: gamma-encoded components in its
/// colour space, each in `0..=1`, and its alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WellColor {
    pub rgb: [f64; 3],
    pub alpha: f32,
}

impl WellColor {
    /// `color` as an input in `mode` keeps it: in its colour space, clipped
    /// into it, without alpha unless `alpha` is set, and in `limited-srgb`
    /// rounded to eight bits a component, halves rounding up.
    pub fn new(color: WideColor, mode: ColorWellMode) -> Self {
        let encoded = if mode.display_p3 {
            color.display_p3()
        } else {
            color.srgb()
        };
        let rgb = encoded.map(|component| {
            let clipped = if component.is_finite() {
                component.clamp(0.0, 1.0)
            } else {
                0.0
            };
            if mode.display_p3 {
                clipped
            } else {
                // Snapped to a millionth of a step first, so a component the
                // colour conversion left a rounding error from a half still
                // rounds as the half does.
                let steps = (clipped * 255.0 * 1e6).round() / 1e6;
                (steps + 0.5).floor() / 255.0
            }
        });
        let alpha = if mode.alpha && color.alpha.is_finite() {
            color.alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        Self { rgb, alpha }
    }

    /// The value HTML serializes this colour to (HTML §4.10.5.1.14,
    /// "serialize a color well control color").
    pub fn serialize(self, mode: ColorWellMode) -> String {
        if !mode.display_p3 && !mode.alpha {
            let [r, g, b] = self.rgb.map(|component| (component * 255.0).round() as u8);
            return format!("#{r:02x}{g:02x}{b:02x}");
        }
        let space = if mode.display_p3 { "display-p3" } else { "srgb" };
        let [r, g, b] = self.rgb.map(css_number);
        let alpha = if self.alpha < 1.0 {
            format!(" / {}", css_number(f64::from(self.alpha)))
        } else {
            String::new()
        };
        format!("color({space} {r} {g} {b}{alpha})")
    }

    /// The colour to draw, in sRGB.
    pub fn draw_color(self, mode: ColorWellMode) -> Color {
        let wide = if mode.display_p3 {
            WideColor::from_display_p3(self.rgb, self.alpha)
        } else {
            WideColor::from_srgb(self.rgb, self.alpha)
        };
        let [r, g, b] = wide.srgb().map(|component| component.clamp(0.0, 1.0) as f32);
        acacia_core::engine::color(r, g, b, self.alpha)
    }
}

/// `text` as a color input in `mode` holds it (HTML §4.10.5.1.14, "update a
/// color well control color"): parsed as a CSS colour, opaque black when it
/// is none, and serialized.
pub fn sanitize(text: &str, mode: ColorWellMode) -> String {
    well_color(text, mode).serialize(mode)
}

/// `text` read as a color input in `mode` reads it.
pub fn well_color(text: &str, mode: ColorWellMode) -> WellColor {
    let color = parse_wide_color(text).unwrap_or(WideColor {
        linear_srgb: [0.0; 3],
        alpha: 1.0,
    });
    WellColor::new(color, mode)
}

/// A number as CSS serializes one in a colour: at most six significant
/// digits, without trailing zeros.
fn css_number(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".to_owned();
    }
    let magnitude = value.abs().log10().floor() as i32;
    let decimals = (5 - magnitude).max(0) as usize;
    let text = format!("{value:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text.as_str()
    };
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

/// Whether `input` is a color input.
pub fn is_color(view: UITreeView<'_, '_>, input: Entity) -> bool {
    control_kind(view, input) == Some(ControlKind::Color)
}

/// What a write of `value` to `input`'s `name` stores instead, when `input`
/// is a color input being given a value: the value sanitized.
pub(crate) fn sanitize_write(view: UITreeView<'_, '_>, input: Entity, name: &str, value: &str) -> Option<String> {
    (name == VALUE && is_color(view, input)).then(|| sanitize(value, ColorWellMode::of(view, input)))
}

/// Serialize `input`'s value again after `name` changed what it serializes
/// to, or took away the value it held.
pub(crate) fn mode_changed(world: &mut World, state: &mut MountedUIInstance, input: Entity, name: &str) {
    if !matches!(name, VALUE | ALPHA | COLORSPACE) {
        return;
    }
    let color_input = {
        let views = UIWorldViews::new(world);
        is_color(views.tree(state), input)
    };
    if color_input {
        initialize_one(world, state, input);
    }
}

/// Bring `input`'s value, when it is a color input, to what its attributes
/// serialize it to.
pub(crate) fn initialize_one(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let sanitized = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        if !is_color(view, input) {
            return;
        }
        let current = view.value(input, VALUE).unwrap_or_default();
        let sanitized = sanitize(current, ColorWellMode::of(view, input));
        (sanitized != current).then_some(sanitized)
    };
    if let Some(sanitized) = sanitized {
        state.set_value_slot(world, input, VALUE, &sanitized);
    }
}

/// The colour `input`'s face shows.
pub fn swatch_color(view: UITreeView<'_, '_>, input: Entity) -> Color {
    let mode = ColorWellMode::of(view, input);
    well_color(view.value(input, VALUE).unwrap_or_default(), mode).draw_color(mode)
}

/// Built-in colour swatch box for `<input type="color">`.
pub fn swatch_box(view: UITreeView<'_, '_>, input: Entity, content: &Rect, opacity: f32) -> Option<ControlPartBox> {
    if content.width() <= 0.0
        || content.height() <= 0.0
        || view.style(input).appearance == acacia_ui_style::Appearance::None
    {
        return None;
    }
    let mut style = acacia_ui_style::ComputedStyle {
        background_color: swatch_color(view, input),
        ..acacia_ui_style::ComputedStyle::default()
    };
    style.border_width = Sides::all(LengthPercentage::Px(1.0));
    style.border_style = Sides::all(BorderStyle::Solid);
    style.border_color = Sides::all(SWATCH_BORDER);
    Some(ControlPartBox {
        layout: *content,
        opacity,
        style,
    })
}

// ---------------------------------------------------------------------------
// Picker
// ---------------------------------------------------------------------------

/// What the picker is editing: the colour as hue in degrees, saturation and
/// value in `0..=1`, and alpha, kept apart from the value so a hue survives
/// a grey, and which strip or area a held pointer is dragging.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorSession {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
    pub alpha: f32,
    pub grab: Option<ColorGrab>,
}

/// What a pointer pressed in the color picker drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorGrab {
    /// The saturation and value area.
    Area,
    /// The hue strip.
    Hue,
    /// The alpha strip.
    Alpha,
}

/// One keyboard step through the picker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorNudge {
    Saturation(f32),
    Value(f32),
    Hue(f32),
}

// The order `build_section` makes the color section's nodes in.
const AREA: usize = 1;
const AREA_THUMB: usize = 2;
const HUE: usize = 3;
const HUE_THUMB: usize = 4;
const ALPHA_STRIP: usize = 5;
const ALPHA_THUMB: usize = 6;
const READOUT: usize = 7;

/// Make the color section under `root`, appending its nodes to `nodes` in
/// the order the constants above name them.
pub(crate) fn build_section(world: &mut World, state: &mut MountedUIInstance, root: Entity, nodes: &mut Vec<Entity>) {
    let area = state.push_picker_node(world, Some(root), "area");
    let area_thumb = state.push_picker_node(world, Some(area), "area-thumb");
    let hue = state.push_picker_node(world, Some(root), "hue");
    let hue_thumb = state.push_picker_node(world, Some(hue), "strip-thumb");
    let alpha = state.push_picker_node(world, Some(root), "alpha");
    let alpha_thumb = state.push_picker_node(world, Some(alpha), "strip-thumb");
    let readout = state.push_picker_node(world, Some(root), "value");
    nodes.extend([area, area_thumb, hue, hue_thumb, alpha, alpha_thumb, readout]);
}

/// Read `input`'s colour into the picker as it opens for it.
pub(crate) fn picker_opened(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let (hue, saturation, value, alpha) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let mode = ColorWellMode::of(view, input);
        let color = well_color(view.value(input, VALUE).unwrap_or_default(), mode);
        let (hue, saturation, value) = rgb_to_hsv(color.rgb.map(|component| component as f32));
        (hue, saturation, value, color.alpha)
    };
    if let Some(picker) = state.input_picker.as_mut() {
        picker.color = ColorSession {
            hue,
            saturation,
            value,
            alpha,
            grab: None,
        };
    }
    sync(world, state, input);
}

/// Show the session the picker is editing for `input`.
fn sync(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let Some(picker) = state.input_picker.as_ref() else {
        return;
    };
    let session = picker.color;
    let nodes = picker.section(PickerSection::Color).to_vec();
    if nodes.len() <= READOUT {
        return;
    }
    let (mode, value) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        (
            ColorWellMode::of(view, input),
            view.value(input, VALUE).unwrap_or_default().to_owned(),
        )
    };
    let opaque = rgb_css(hsv_to_rgb(session.hue, session.saturation, session.value));
    let pure = rgb_css(hsv_to_rgb(session.hue, 1.0, 1.0));
    state.set_picker_style(world, nodes[AREA], &format!("background-color: {pure}"));
    state.set_picker_style(
        world,
        nodes[AREA_THUMB],
        &format!(
            "left: {}%; top: {}%; background-color: {opaque}",
            session.saturation * 100.0,
            (1.0 - session.value) * 100.0
        ),
    );
    state.set_picker_style(
        world,
        nodes[HUE_THUMB],
        &format!("left: {}%", session.hue / 360.0 * 100.0),
    );
    state.set_picker_shown(world, nodes[ALPHA_STRIP], mode.alpha);
    state.set_picker_style(
        world,
        nodes[ALPHA_STRIP],
        &format!("background-image: linear-gradient(to right, rgba(0, 0, 0, 0), {opaque})"),
    );
    state.set_picker_style(world, nodes[ALPHA_THUMB], &format!("left: {}%", session.alpha * 100.0));
    state.set_picker_text(world, nodes[READOUT], &value);
}

/// The part of the color picker `node` is in that a pointer can drag.
pub fn grab_at(view: UITreeView<'_, '_>, node: Entity) -> Option<ColorGrab> {
    let mut current = Some(node);
    while let Some((at, part)) = current.and_then(|node| picker::part_at(view, node)) {
        match part {
            "area" => return Some(ColorGrab::Area),
            "hue" => return Some(ColorGrab::Hue),
            "alpha" => return Some(ColorGrab::Alpha),
            _ => current = view.parent(at),
        }
    }
    None
}

/// Start dragging `grab` with a pointer pressed at `position`.
pub fn press(world: &mut World, state: &mut MountedUIInstance, grab: ColorGrab, position: [f32; 2]) -> bool {
    if let Some(picker) = state.input_picker.as_mut() {
        picker.color.grab = Some(grab);
    }
    drag(world, state, position)
}

/// Stop dragging.
pub fn release(state: &mut MountedUIInstance) {
    if let Some(picker) = state.input_picker.as_mut() {
        picker.color.grab = None;
    }
}

/// Whether a pointer is dragging in the color picker.
pub fn dragging(state: &MountedUIInstance) -> bool {
    state
        .input_picker
        .as_ref()
        .is_some_and(|picker| picker.color.grab.is_some())
}

/// Move what the held pointer drags to `position`, in canvas space,
/// reporting whether the input's value changed.
pub fn drag(world: &mut World, state: &mut MountedUIInstance, position: [f32; 2]) -> bool {
    let Some(input) = picker::open_owner(state) else {
        return false;
    };
    let Some((grab, target, mut session)) = state.input_picker.as_ref().and_then(|picker| {
        let grab = picker.color.grab?;
        let nodes = picker.section(PickerSection::Color);
        let target = match grab {
            ColorGrab::Area => nodes.get(AREA),
            ColorGrab::Hue => nodes.get(HUE),
            ColorGrab::Alpha => nodes.get(ALPHA_STRIP),
        }?;
        Some((grab, *target, picker.color))
    }) else {
        return false;
    };
    let Some(rect) = state.layout_rect(world, target) else {
        return false;
    };
    let fraction = |at: f32, start: f32, length: f32| {
        if length > 0.0 {
            ((at - start) / length).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let x = fraction(position[0], rect.x(), rect.width());
    let y = fraction(position[1], rect.y(), rect.height());
    match grab {
        ColorGrab::Area => {
            session.saturation = x;
            session.value = 1.0 - y;
        }
        ColorGrab::Hue => session.hue = x * 360.0,
        ColorGrab::Alpha => session.alpha = x,
    }
    edit(world, state, input, session)
}

/// Step the colour by `nudge`, reporting whether the input's value changed.
pub fn nudge(world: &mut World, state: &mut MountedUIInstance, nudge: ColorNudge) -> bool {
    let Some(input) = picker::open_owner(state) else {
        return false;
    };
    let Some(mut session) = state.input_picker.as_ref().map(|picker| picker.color) else {
        return false;
    };
    match nudge {
        ColorNudge::Saturation(by) => session.saturation = (session.saturation + by).clamp(0.0, 1.0),
        ColorNudge::Value(by) => session.value = (session.value + by).clamp(0.0, 1.0),
        ColorNudge::Hue(by) => session.hue = (session.hue + by).rem_euclid(360.0),
    }
    edit(world, state, input, session)
}

/// Make `session` what the picker edits and write the colour it stands for
/// as `input`'s value, reporting whether the value changed.
fn edit(world: &mut World, state: &mut MountedUIInstance, input: Entity, session: ColorSession) -> bool {
    if let Some(picker) = state.input_picker.as_mut() {
        picker.color = session;
    }
    let mode = {
        let views = UIWorldViews::new(world);
        ColorWellMode::of(views.tree(state), input)
    };
    let rgb = hsv_to_rgb(session.hue, session.saturation, session.value).map(f64::from);
    let wide = if mode.display_p3 {
        WideColor::from_display_p3(rgb, session.alpha)
    } else {
        WideColor::from_srgb(rgb, session.alpha)
    };
    let value = WellColor::new(wide, mode).serialize(mode);
    let changed = picker::write_value(world, state, input, &value);
    sync(world, state, input);
    changed
}

fn rgb_css([r, g, b]: [f32; 3]) -> String {
    let [r, g, b] = [r, g, b].map(|component| (component.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Hue in degrees, saturation and value of gamma-encoded components.
pub fn rgb_to_hsv([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta <= 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let saturation = if max <= 0.0 { 0.0 } else { delta / max };
    (hue, saturation, max)
}

/// The gamma-encoded components of a hue in degrees, saturation and value.
pub fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> [f32; 3] {
    let chroma = value * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let x = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = value - chroma;
    [r + m, g + m, b + m]
}
