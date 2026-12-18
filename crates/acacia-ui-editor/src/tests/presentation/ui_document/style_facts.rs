//! The inspector's style-rule rows are the engine's reading of the document's
//! own CSS, presented.

use super::super::ui_document_inspector_rows;
use acacia_editor::state::AssetEntry;

/// A document whose embedded sheet uses every construct a plain declaration
/// list cannot express: a surface condition, a container condition, a custom
/// state, a pseudo-element, and an animation.
const RICH_STYLE_DOCUMENT: &str = concat!(
    "<!DOCTYPE html><html><head><style>\n",
    "#panel { color: white; }\n",
    "#panel:state(open) { opacity: 1; }\n",
    "#panel::before { content: \"*\"; }\n",
    "@media (min-width: 600px) { #panel { width: 480px; } }\n",
    "@container card (min-width: 300px) { #panel { gap: 12px; } }\n",
    "@keyframes pulse { from { opacity: 0; } to { opacity: 1; } }\n",
    "</style></head><body>",
    "<div acacia-id=\"panel\" id=\"panel\"></div>",
    "</body></html>"
);

/// The name and value of every style-rule row.
fn style_fact_pairs(markup: &str) -> Vec<(String, String)> {
    let temp = tempfile::tempdir().unwrap();
    let document_path = temp.path().join("assets/ui/hud.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(&document_path, markup).unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "ui-asset",
        "hud.html",
        "acacia.uicore.compileduidocument",
        "assets/ui/hud.html",
    )]);
    state.select_asset("ui-asset");

    let snapshot = state.snapshot();
    ui_document_inspector_rows(&snapshot, "ui-asset", "panel", false)
        .expect("a selected UI document asset has inspector rows")
        .rows
        .iter()
        .filter(|row| row.group.as_str() == "Style Rules")
        .map(|row| (row.name.to_string(), row.value.to_string()))
        .collect()
}

/// Conditions, states, pseudo-elements and animations are all read off the
/// sheet by the engine's own parser, so the panel reports what the runtime
/// will do rather than what a scan of the CSS text guessed.
#[test]
fn the_conditions_states_and_animations_a_document_declares_are_reported() {
    let pairs = style_fact_pairs(RICH_STYLE_DOCUMENT);

    let surface = pairs
        .iter()
        .find(|(name, _)| name == "Surface")
        .expect("the media condition is reported");
    assert!(
        surface.1.contains("min-width") && surface.1.contains("1 rule"),
        "a surface condition names its question and what stands under it: {surface:?}"
    );

    let container = pairs
        .iter()
        .find(|(name, _)| name == "Container")
        .expect("the container condition is reported");
    assert!(
        container.1.contains("card") && container.1.contains("1 rule"),
        "a container condition names the container it asks: {container:?}"
    );

    assert!(
        pairs.contains(&("States".to_string(), "open".to_string())),
        "the states this document's rules ask about: {pairs:?}"
    );
    assert!(
        pairs.contains(&("Pseudo-elements".to_string(), "::before".to_string())),
        "only the pseudo-elements a rule actually styles: {pairs:?}"
    );
    assert!(
        pairs.contains(&("Keyframes pulse".to_string(), "2 blocks".to_string())),
        "every animation the sheet declares, with the blocks it holds: {pairs:?}"
    );
}

/// A document whose CSS is plain declarations declares none of this, so the
/// section stays out of the panel rather than showing four empty rows.
#[test]
fn a_document_of_plain_rules_shows_no_style_rule_section() {
    let pairs = style_fact_pairs(concat!(
        "<!DOCTYPE html><html><head><style>#panel { color: white; }</style></head><body>",
        "<div acacia-id=\"panel\" id=\"panel\"></div>",
        "</body></html>"
    ));

    assert!(pairs.is_empty(), "{pairs:?}");
}
