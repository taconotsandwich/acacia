//! Helper functions shared by `cascade`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_text::{FontMetrics, FontUnitMetrics};

use super::MatchedDeclaration;
use crate::computed::ComputedStyle;
use crate::custom::{self, CustomProperties};
use crate::media::MediaEnvironment;
use crate::property::{Display, Float, LineHeight, Position};
use crate::selector::DomAccess;
use crate::specified::{CssWideKeyword, Declaration, SpecifiedValue, parse_css_wide_keyword};

fn parse_html_dimension(raw: &str, nonzero: bool) -> Option<String> {
    let trimmed = raw.trim_start_matches(['\t', '\n', '\x0c', '\r', ' ']);
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        let dot = i;
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac_start {
            i = dot;
        }
    }
    let num_str = &trimmed[..i];
    let value: f64 = num_str.parse().ok()?;
    if !value.is_finite() || value < 0.0 || (nonzero && value == 0.0) {
        return None;
    }
    let unit = if bytes.get(i) == Some(&b'%') { "%" } else { "px" };
    Some(format!("{num_str}{unit}"))
}

pub(super) fn svg_presentation_declarations(dom: &dyn DomAccess, node_index: Entity) -> Vec<Declaration> {
    let tag = dom.tag(node_index);
    let mut decls = Vec::new();
    if matches!(tag, "svg" | "path" | "circle" | "line" | "rect") {
        for attr in ["fill", "stroke", "stroke-linecap", "stroke-linejoin"] {
            let Some(value) = dom.attribute(node_index, attr) else {
                continue;
            };
            if value.contains(';') || value.contains('{') || value.contains('}') {
                continue;
            }
            let css = format!("{attr}: {value};");
            for decl in crate::parser::parse_inline_style(&css) {
                if !decl.important {
                    decls.push(decl);
                }
            }
        }
        return decls;
    }
    let (width_nonzero, has_width) = match tag {
        "table" | "td" | "th" | "col" | "colgroup" => (true, true),
        _ => (false, false),
    };
    let (height_nonzero, has_height) = match tag {
        "table" | "td" | "th" => (true, true),
        "tr" | "tbody" | "thead" | "tfoot" => (false, true),
        _ => (false, false),
    };
    if has_width
        && let Some(raw) = dom.attribute(node_index, "width")
        && let Some(dim) = parse_html_dimension(raw, width_nonzero)
    {
        let css = format!("width: {dim};");
        for decl in crate::parser::parse_inline_style(&css) {
            if !decl.important {
                decls.push(decl);
            }
        }
    }
    if has_height
        && let Some(raw) = dom.attribute(node_index, "height")
        && let Some(dim) = parse_html_dimension(raw, height_nonzero)
    {
        let css = format!("height: {dim};");
        for decl in crate::parser::parse_inline_style(&css) {
            if !decl.important {
                decls.push(decl);
            }
        }
    }
    decls
}

/// The `ch` and `ex` of the first available font of the font `style` asks for.
pub(super) fn font_unit_metrics(fonts: &dyn FontMetrics, style: &ComputedStyle) -> FontUnitMetrics {
    fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style)
}

pub(super) fn stops_text_decoration_propagation(style: &ComputedStyle, is_replaced: bool) -> bool {
    is_replaced
        || matches!(
            style.display,
            Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable
        )
        || style.float != Float::None
        || matches!(style.position, Position::Absolute | Position::Fixed)
}

/// Custom properties are resolved before anything reads them: a
/// longhand's value can name one, and one can name another.
pub(super) fn custom_environment<'a>(
    inherited: &Arc<CustomProperties>,
    matched: &[MatchedDeclaration<'a>],
    winners: &[usize],
) -> (Arc<CustomProperties>, BTreeSet<String>, BTreeSet<String>) {
    let mut declared: BTreeMap<&str, &SpecifiedValue> = BTreeMap::new();
    let mut reads: BTreeSet<String> = BTreeSet::new();
    for &index in winners {
        let value = matched[index].value;
        reads.extend(value.references().iter().cloned());
        if let Some(name) = value.custom_property() {
            declared.insert(name, value);
        }
    }
    let environment = custom::environment(inherited, &declared);
    let declares = declared
        .iter()
        .filter(|(_, value)| {
            !matches!(
                value.wide_keyword_kind(),
                Some(CssWideKeyword::Inherit | CssWideKeyword::Unset)
            )
        })
        .map(|(name, _)| (*name).to_owned())
        .collect();
    (environment, reads, declares)
}

/// What the root element starts from before its own declarations: the
/// initial style, with its font at the initial size the reader's text scale
/// makes, which `rem` and `rlh` in the root's own `font-size` and
/// `line-height` stand for too, as a browser's default font size does.
pub(super) fn root_start(media: MediaEnvironment) -> ComputedStyle {
    let font_size = media.initial_font_size();
    ComputedStyle {
        font_size,
        root_font_size: font_size,
        root_line_height: LineHeight::Normal.resolve(font_size, FontUnitMetrics::default()),
        ..ComputedStyle::default()
    }
}

/// Whether the winning `font-size` declaration `value` leaves its element at
/// the initial size, which follows the text scale: `initial` does anywhere,
/// and so does a keyword that inherits on the root, which has nothing to
/// inherit. A sheet reads `initial` where it is written, so the keyword is
/// found in the text as written; `revert` never wins, since the cascade
/// rolls back past it.
pub(super) fn takes_initial_font_size(value: &SpecifiedValue, environment: &CustomProperties, root: bool) -> bool {
    match parse_css_wide_keyword(value.css()).or_else(|| value.substituted_wide_keyword(environment)) {
        Some(CssWideKeyword::Initial) => true,
        Some(CssWideKeyword::Inherit | CssWideKeyword::Unset) => root,
        Some(CssWideKeyword::Revert) | None => false,
    }
}
