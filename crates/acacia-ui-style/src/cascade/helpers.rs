//! Helper functions shared by `cascade`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_text::{FontMetrics, FontUnitMetrics};

use super::MatchedDeclaration;
use crate::computed::ComputedStyle;
use crate::custom::{self, CustomProperties};
use crate::property::{Display, Float, Position};
use crate::selector::DomAccess;
use crate::specified::{CssWideKeyword, Declaration, SpecifiedValue};

pub(super) fn svg_presentation_declarations(dom: &dyn DomAccess, node_index: Entity) -> Vec<Declaration> {
    if !matches!(dom.tag(node_index), "svg" | "path" | "circle" | "line" | "rect") {
        return Vec::new();
    }
    let mut decls = Vec::new();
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
