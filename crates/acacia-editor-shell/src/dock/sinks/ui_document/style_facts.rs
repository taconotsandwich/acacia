//! What the document's own CSS declares beyond one value per property: the
//! conditions its rules stand under, the custom states they ask about, the
//! pseudo-elements they style, and the animations they declare.
//!
//! The shell owns the order and the wording here and nothing else. Every fact
//! comes from the engine's stylesheet parser through
//! [`acacia_editor::ui_document::ui_style_facts`], so a condition form the
//! engine learns to read, or a state a rule starts asking about, reaches the
//! inspector without a list here being edited.
//!
//! These rows are read-only on purpose. A condition, a state and a keyframe
//! are written in CSS source and edited as source through the stylesheet rows;
//! restating them as fields would put a second grammar of at-rules in the
//! editor, which is the one thing this panel does not do.

use acacia_editor::state::AssetEntry;
use acacia_editor::ui_document::{UiDocumentOutlineRow, UiStyleConditionKind, UiStyleFacts};
use slint::SharedString;

use super::super::blank_inspector_row;
use super::UiDocumentStyleSource;
use crate::InspectorRow;

/// The rows describing what `sources` declare, or none when they declare
/// nothing beyond plain rules.
pub(super) fn ui_document_style_fact_rows(
    asset: &AssetEntry,
    selected: &UiDocumentOutlineRow,
    sources: &[UiDocumentStyleSource],
) -> Vec<InspectorRow> {
    let source_refs = sources
        .iter()
        .map(|source| acacia_editor::ui_document::UiStylesheetSource {
            kind: source.kind,
            key: source.key.as_str(),
            css: source.css.as_str(),
        })
        .collect::<Vec<_>>();
    let facts = acacia_editor::ui_document::ui_style_facts(&source_refs);
    if facts.is_empty() {
        return Vec::new();
    }

    let mut rows = vec![ui_style_fact_section_row(&facts)];
    for condition in &facts.conditions {
        rows.push(ui_style_fact_row(
            asset,
            selected,
            match condition.kind {
                UiStyleConditionKind::Surface => "Surface",
                UiStyleConditionKind::Container => "Container",
            },
            &format!(
                "{} ({} {})",
                condition.text,
                condition.rules,
                plural(condition.rules, "rule", "rules")
            ),
        ));
    }
    if !facts.states.is_empty() {
        rows.push(ui_style_fact_row(
            asset,
            selected,
            "States",
            &facts.states.join(", "),
        ));
    }
    if !facts.pseudo_elements.is_empty() {
        rows.push(ui_style_fact_row(
            asset,
            selected,
            "Pseudo-elements",
            &facts.pseudo_elements.join(", "),
        ));
    }
    for animation in &facts.animations {
        rows.push(ui_style_fact_row(
            asset,
            selected,
            &format!("Keyframes {}", animation.name),
            &format!(
                "{} {}",
                animation.blocks,
                plural(animation.blocks, "block", "blocks")
            ),
        ));
    }

    rows
}

/// The section header, summarising what the sources declare so the count is
/// readable while the section is collapsed.
fn ui_style_fact_section_row(facts: &UiStyleFacts) -> InspectorRow {
    let mut row = blank_inspector_row("ui-authoring-section");
    row.group = SharedString::from("UI Style");
    row.name = SharedString::from("Style Rules");
    row.value = SharedString::from(format!(
        "{} conditional, {} states, {} animations",
        facts.conditions.len(),
        facts.states.len(),
        facts.animations.len()
    ));
    row
}

fn ui_style_fact_row(
    asset: &AssetEntry,
    selected: &UiDocumentOutlineRow,
    name: &str,
    value: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from("Style Rules");
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.component = SharedString::from(selected.id.as_str());
    row.raw_value = SharedString::from(asset.id.as_str());
    row
}

/// `singular` for one of something and `plural` for any other count.
fn plural(count: usize, singular: &'static str, plural: &'static str) -> &'static str {
    if count == 1 {
        singular
    } else {
        plural
    }
}
