use super::*;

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
