use super::*;

use acacia_ui_style::{RangeClass, TextDecorationLine, TextDecorationThickness};
use acacia_ui_text::DecorationRun;

/// One set of rules: which lines are drawn over a run, in which style, how
/// thick and in what colour.
pub(super) struct Rules {
    pub(super) lines: TextDecorationLine,
    pub(super) style: TextDecorationStyle,
    pub(super) thickness: TextDecorationThickness,
    pub(super) color: [f32; 4],
}

impl Rules {
    /// The rules a range class asks for over the text it covers, or `None`
    /// when it declared no lines. Like an inline element's, they are drawn in
    /// the range's own colour, and what the class did not declare is at its
    /// initial value rather than the element's.
    pub(super) fn of_range(class: &RangeClass, color: Color, opacity: f32) -> Option<Self> {
        let lines = class.text_decoration_line?;
        let ink = class.color.unwrap_or(color);
        Some(Self {
            lines,
            style: class.text_decoration_style.unwrap_or_default(),
            thickness: class.text_decoration_thickness.unwrap_or_default(),
            color: linear_rgba(
                class.text_decoration_color.unwrap_or_default().resolve(ink),
                opacity,
            ),
        })
    }

    /// Push these rules over `run`, whose left edge is at `x` and whose
    /// placements are measured down from `y`. Underline and overline go in
    /// with the other rects, behind the glyphs; line-through goes over them,
    /// which is the painting order CSS Text Decoration states.
    pub(super) fn push(&self, geo: &mut NodeGeometry, run: &DecorationRun, x: f32, y: f32) {
        let mut rule = |top: f32, from_font: f32, over_text: bool| {
            let bucket = if over_text {
                &mut geo.over_text_rects
            } else {
                &mut geo.rects
            };
            let height = self.thickness.resolve(from_font);
            push_rule(
                bucket,
                self.style,
                x,
                y + top,
                run.width,
                height,
                self.color,
            );
        };
        if self.lines.underline {
            rule(run.underline_top, run.underline_thickness, false);
        }
        if self.lines.overline {
            rule(run.overline_top, run.underline_thickness, false);
        }
        if self.lines.line_through {
            rule(run.line_through_top, run.line_through_thickness, true);
        }
    }
}

/// Push the rects one rule draws, in the style the author asked for.
///
/// Every style is drawn from the one placement the shaper made: `x`, `top` and
/// `width` are where the font said the rule goes, `thickness` is how thick it
/// is drawn. A style that repeats a pattern measures the pattern in `unit`,
/// which is the thickness but never under a pixel, so a hairline rule still
/// reads as dotted instead of as a row of touching dots.
pub(super) fn push_rule(
    out: &mut Vec<UiRectInstance>,
    style: TextDecorationStyle,
    x: f32,
    top: f32,
    width: f32,
    thickness: f32,
    color: [f32; 4],
) {
    let unit = thickness.max(1.0);
    match style {
        TextDecorationStyle::Solid => push(out, x, top, width, thickness, color),
        // Two rules a gap apart, hung from the placement the font gave, so the
        // upper of the pair is where the single rule would have been.
        TextDecorationStyle::Double => {
            push(out, x, top, width, thickness, color);
            push(out, x, top + 2.0 * unit, width, thickness, color);
        }
        TextDecorationStyle::Dotted => {
            push_pattern(out, x, top, width, thickness, color, unit, 2.0 * unit)
        }
        TextDecorationStyle::Dashed => {
            push_pattern(out, x, top, width, thickness, color, 3.0 * unit, 5.0 * unit)
        }
        TextDecorationStyle::Wavy => push_wave(out, x, top, width, thickness, color, unit),
    }
}

/// A rule broken into marks `mark` long that repeat every `period`. The mark
/// the end of the run falls inside is cut there rather than overhanging the
/// text it marks.
#[allow(clippy::too_many_arguments)]
fn push_pattern(
    out: &mut Vec<UiRectInstance>,
    x: f32,
    top: f32,
    width: f32,
    thickness: f32,
    color: [f32; 4],
    mark: f32,
    period: f32,
) {
    let mut offset = 0.0;
    while offset < width {
        push(
            out,
            x + offset,
            top,
            mark.min(width - offset),
            thickness,
            color,
        );
        offset += period;
    }
}

/// A triangle wave: the rule steps one `unit` down and back up over a period of
/// six steps, so it swings through three units and reads as a squiggle at text
/// sizes. Its crest is where a solid rule would have been drawn, so a wavy rule
/// marks the same text from the same placement.
#[allow(clippy::too_many_arguments)]
fn push_wave(
    out: &mut Vec<UiRectInstance>,
    x: f32,
    top: f32,
    width: f32,
    thickness: f32,
    color: [f32; 4],
    unit: f32,
) {
    let mut offset = 0.0;
    let mut step = 0usize;
    while offset < width {
        let level = match step % 6 {
            phase @ 0..=2 => phase,
            phase => 5 - phase,
        };
        push(
            out,
            x + offset,
            top + level as f32 * unit,
            unit.min(width - offset),
            thickness,
            color,
        );
        offset += unit;
        step += 1;
    }
}

fn push(
    out: &mut Vec<UiRectInstance>,
    x: f32,
    top: f32,
    width: f32,
    thickness: f32,
    color: [f32; 4],
) {
    if width <= 0.0 || thickness <= 0.0 {
        return;
    }
    out.push(UiRectInstance::fill(
        [x, top],
        [width, thickness],
        color,
        [0.0; 4],
    ));
}
