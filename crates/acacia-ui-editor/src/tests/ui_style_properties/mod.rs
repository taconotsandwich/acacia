//! An authoring field is one registry row, never a copy of one.

use acacia_ui_style::{UiEditorControl, longhands, shorthand_css_names, shorthand_longhands};

use super::{UiPropertyId, ui_style_authoring_field};

#[test]
fn every_longhand_is_authorable_as_its_own_registry_row() {
    for row in longhands() {
        let field = ui_style_authoring_field(row.name())
            .unwrap_or_else(|| panic!("`{}` is a canonical longhand", row.name()));
        assert_eq!(field.id(), Some(row.id()));
        assert_eq!(field.css_name(), row.name());
        assert_eq!(field.control(), row.editor_control());
        assert_eq!(field.keywords(), row.keywords());
    }
}

/// A shorthand is authorable in CSS source but reaches no cascade, so it has no
/// identifier and offers no keyword set of its own.
#[test]
fn every_shorthand_is_authorable_without_an_identifier() {
    for name in shorthand_css_names() {
        let field =
            ui_style_authoring_field(name).unwrap_or_else(|| panic!("`{name}` is a shorthand"));
        assert_eq!(field.id(), None);
        assert_eq!(field.css_name(), name);
        assert!(field.keywords().is_empty());
    }
}

/// A shorthand takes the control its expansion agrees on, so a shorthand of
/// four colors still edits as a color and one of mixed parts is CSS text.
#[test]
fn a_shorthand_is_edited_with_the_control_its_longhands_agree_on() {
    let border_color = ui_style_authoring_field("border-color").expect("a shorthand");
    assert_eq!(border_color.control(), UiEditorControl::Color);
    for id in shorthand_longhands("border-color") {
        let longhand = acacia_ui_style::descriptor(id).expect("an expanded longhand");
        assert_eq!(longhand.editor_control(), UiEditorControl::Color);
    }

    assert_eq!(
        ui_style_authoring_field("border-radius")
            .expect("a shorthand")
            .control(),
        UiEditorControl::Length
    );
    assert_eq!(
        ui_style_authoring_field("border-image")
            .expect("a shorthand")
            .control(),
        UiEditorControl::Text
    );
}

#[test]
fn a_name_the_engine_does_not_implement_is_no_field() {
    assert_eq!(ui_style_authoring_field("wiggle"), None);
    assert_eq!(ui_style_authoring_field(""), None);
    assert_eq!(ui_style_authoring_field("Display"), None);
}

/// The label is the registry name and nothing else, so no inspector row can
/// name a property other than the one it writes.
#[test]
fn a_label_is_the_registry_name_an_inspector_spells_out() {
    let label = |name: &str| {
        ui_style_authoring_field(name)
            .unwrap_or_else(|| panic!("`{name}` is a property"))
            .label()
    };
    assert_eq!(label("display"), "Display");
    assert_eq!(label("background-color"), "Background Color");
    assert_eq!(label("border-top-left-radius"), "Border Top Left Radius");
    assert_eq!(label("margin"), "Margin");
}

#[test]
fn a_longhand_field_carries_a_usable_identifier() {
    let width = ui_style_authoring_field("width").expect("a canonical longhand");
    let id: UiPropertyId = width.id().expect("a longhand has an identifier");
    assert_eq!(
        acacia_ui_style::longhand_css_name(id),
        Some(width.css_name())
    );
}
