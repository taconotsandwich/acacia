//! The inspector's style rows are the engine's property registry, grouped.

use std::collections::HashSet;

use crate::ui_style_properties::{UiEditorControl, ui_style_authoring_field};
use acacia_editor::state::AssetEntry;

use super::super::style_specs::UI_STYLE_GROUPS;
use super::super::ui_document_inspector_rows;

/// The shell names the properties its sections offer; the engine says whether
/// each one exists. A name the registry does not implement, or the same
/// property offered twice, fails here rather than in a running editor.
#[test]
fn every_offered_property_is_one_engine_property() {
    let mut seen = HashSet::new();
    for group in UI_STYLE_GROUPS {
        assert!(!group.properties.is_empty(), "`{}` is empty", group.title);
        for css_name in group.properties {
            let field = ui_style_authoring_field(css_name)
                .unwrap_or_else(|| panic!("`{css_name}` must be a property the engine implements"));
            assert_eq!(
                field.css_name(),
                *css_name,
                "the section must spell `{css_name}` the way the registry does"
            );
            assert!(seen.insert(*css_name), "`{css_name}` is offered twice");
        }
    }
}

/// Every style row is labelled with its property's own CSS name and edited with
/// the control that property's registry row declares, so a property that gains
/// a keyword or changes control in the engine changes here without an edit.
#[test]
fn every_style_row_carries_its_registry_control() {
    let temp = tempfile::tempdir().unwrap();
    let document_path = temp.path().join("assets/ui/hud.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
        &document_path,
        "<html><body><panel data-acacia-id=\"panel-root\" id=\"panel-root\"></panel></body></html>",
    )
    .unwrap();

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
    let rows = ui_document_inspector_rows(&snapshot, "", "", false)
        .expect("a selected UI document asset has inspector rows");
    let style_rows = rows
        .rows
        .iter()
        .filter(|row| {
            row.editor_kind.as_str().starts_with("ui-style-")
                && row.editor_kind.as_str() != "ui-style-section"
        })
        .collect::<Vec<_>>();
    assert!(!style_rows.is_empty());

    for row in style_rows {
        let field = ui_style_authoring_field(row.field_key.as_str())
            .unwrap_or_else(|| panic!("`{}` is a property the engine has", row.field_key));
        let editor_kind = match field.control() {
            UiEditorControl::Keyword => "ui-style-enum",
            UiEditorControl::Color => "ui-style-color",
            UiEditorControl::Length
            | UiEditorControl::Number { .. }
            | UiEditorControl::Integer
            | UiEditorControl::Text => "ui-style-text",
        };
        assert_eq!(
            row.editor_kind.as_str(),
            editor_kind,
            "`{}` is edited with the wrong control",
            row.field_key
        );
        assert_eq!(row.name.as_str(), field.label());
        // Only a keyword control offers its keywords as a closed list of
        // variants; a length that also takes `auto` is still typed, not picked.
        let variants = match field.control() {
            UiEditorControl::Keyword => field.keywords().len(),
            _ => 0,
        };
        assert_eq!(row.variants.len(), variants);
    }
}

use crate::presentation::ui_document::css_swatch_color;
use acacia_editor::theme::Rgba8;
#[test]
fn css_swatch_color_handles_hex_and_named_values() {
    assert_eq!(
        css_swatch_color("#3c2a1f"),
        Rgba8::new(0x3c, 0x2a, 0x1f, 255)
    );
    assert_eq!(css_swatch_color("#fff"), Rgba8::new(255, 255, 255, 255));
    assert_eq!(css_swatch_color("white"), Rgba8::new(255, 255, 255, 255));
    assert_eq!(css_swatch_color("transparent"), Rgba8::new(0, 0, 0, 0));
}
