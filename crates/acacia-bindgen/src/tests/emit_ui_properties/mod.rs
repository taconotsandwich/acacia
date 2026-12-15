//! The committed C# enums are checked against a fresh emission, and every
//! identifier in them is the registry's own.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_ui_api::{STATE_PROPERTIES, UIPropertyAccess};
use acacia_ui_style::longhands;

use super::{CSHARP_PROPERTY_IDS_PATH, emit_csharp_property_surfaces, is_event_control_subject, pascal_case};
use crate::api_sources::workspace_root;
use crate::emit_ui_property_accessors::CSHARP_PROPERTY_ACCESSORS_PATH;

/// Set to rewrite the committed enums after a registry row changes.
const UPDATE: &str = "UPDATE_UI_PROPERTY_SURFACES";

fn committed_path(relative: &str) -> PathBuf {
    workspace_root().join("dotnet/Acacia").join(relative)
}

/// The text the registry emits today for the surface committed at `relative`.
fn emitted(relative: &str) -> String {
    emit_csharp_property_surfaces()
        .into_iter()
        .find(|(path, _)| path == relative)
        .unwrap_or_else(|| panic!("`{relative}` is one of the emitted surfaces"))
        .1
}

/// `Name = 123,` members of the enum, in order.
fn members(source: &str) -> Vec<(u32, String)> {
    source
        .lines()
        .filter_map(|line| line.trim().strip_suffix(','))
        .filter_map(|member| member.split_once(" = "))
        .map(|(name, id)| {
            (
                id.parse().unwrap_or_else(|_| panic!("`{id}` is a number")),
                name.to_string(),
            )
        })
        .collect()
}

/// The committed enums are exactly what the registry emits today. They are the
/// checked manifest of the managed property surface: a registry row that
/// changed without regeneration fails here and in `just check bindgen`,
/// naming the line that moved rather than dumping the file.
#[test]
fn the_committed_enum_is_a_fresh_emission_of_the_registry() {
    for (relative, emitted) in emit_csharp_property_surfaces() {
        check_surface(&committed_path(&relative), &emitted);
    }
}

/// One surface, compared against the file committed for it.
fn check_surface(path: &Path, emitted: &str) {
    if std::env::var_os(UPDATE).is_some() {
        let parent = path.parent().expect("the enum lives in a directory");
        fs::create_dir_all(parent).unwrap_or_else(|error| panic!("create {parent:?}: {error}"));
        fs::write(path, emitted).unwrap_or_else(|error| panic!("write {path:?}: {error}"));
        return;
    }

    let committed = fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    if committed == emitted {
        return;
    }
    let emitted_lines: Vec<&str> = emitted.lines().collect();
    let committed_lines: Vec<&str> = committed.lines().collect();
    let difference = emitted_lines
        .iter()
        .zip(committed_lines.iter())
        .position(|(left, right)| left != right)
        .unwrap_or(emitted_lines.len().min(committed_lines.len()));
    panic!(
        "{} no longer matches the property registry.\n\
         first difference at line {}:\n\
           registry:  {}\n\
           committed: {}\n\
         regenerate with: {UPDATE}=1 cargo test -p acacia-bindgen --features ui",
        path.display(),
        difference + 1,
        emitted_lines.get(difference).unwrap_or(&"<end of file>"),
        committed_lines.get(difference).unwrap_or(&"<end of file>"),
    );
}

/// Every event-subject property with the name managed code spells it by:
/// animatable CSS longhands plus `-acacia-material`, then control-change
/// subjects.
fn registry() -> Vec<(u32, String)> {
    let style = longhands()
        .iter()
        .filter(|row| row.access().allows(UIPropertyAccess::ANIMATE) || row.name() == "-acacia-material")
        .map(|row| (row.id().value(), pascal_case(row.name())));
    let state = STATE_PROPERTIES
        .iter()
        .filter(|row| is_event_control_subject(row.id))
        .map(|row| (row.id.value(), pascal_case(row.name)));
    style.chain(state).collect()
}

/// The enum carries the reachable event-subject identifiers, in the registry's
/// order, and nothing else.
#[test]
fn the_enum_carries_the_registry_identifiers() {
    let registry = registry();
    let emitted = members(&emitted(CSHARP_PROPERTY_IDS_PATH));
    assert_eq!(emitted, registry);
    assert!(emitted.contains(&(60, "Width".to_string())));
    assert!(emitted.contains(&(150, "BackgroundColor".to_string())));
    assert!(emitted.contains(&(153, "BackgroundPosition".to_string())));
    assert!(emitted.contains(&(321, "AcaciaMaterial".to_string())));
    assert!(emitted.contains(&(1000, "Text".to_string())));
    assert!(emitted.contains(&(1001, "Value".to_string())));
    assert!(emitted.contains(&(1002, "SelectedIndex".to_string())));
    assert!(emitted.contains(&(1003, "SelectedKeys".to_string())));
    assert!(emitted.contains(&(1051, "TextSelection".to_string())));
    assert!(!emitted.iter().any(|(_, name)| matches!(
        name.as_str(),
        "Display"
            | "BackgroundImage"
            | "TransitionProperty"
            | "AcaciaAudioCuePointerenter"
            | "Checked"
            | "Rect"
            | "StrokeWidth"
    )));
}

/// The committed file is read back as well as emitted, so an enum edited by
/// hand cannot pass while the generator is correct.
#[test]
fn the_committed_enum_agrees_with_the_registry_identifiers() {
    let committed = fs::read_to_string(committed_path(CSHARP_PROPERTY_IDS_PATH)).expect("read the enum");
    let ids: Vec<u32> = registry().into_iter().map(|(id, _)| id).collect();
    assert_eq!(
        members(&committed).into_iter().map(|(id, _)| id).collect::<Vec<_>>(),
        ids
    );
}

/// A typed accessor exists for exactly what its row allows: a getter when the
/// state may be read, a setter when it may be written, and a nullable pair
/// when it may be cleared.
#[test]
fn typed_accessors_follow_what_each_row_allows() {
    let accessors = emitted(CSHARP_PROPERTY_ACCESSORS_PATH);
    let has = |member: &str| accessors.contains(member);
    assert!(has("bool TryGetChecked(UIElementId element, out bool value)"));
    assert!(has("bool TrySetChecked(UIElementId element, bool value)"));
    // A value is a number on a range control and text on a text field.
    assert!(has("bool TryGetValue(UIElementId element, out double value)"));
    assert!(has("bool TryGetValue(UIElementId element, out string value)"));
    // A selection may hold nothing.
    assert!(has("bool TryGetSelectedIndex(UIElementId element, out long? value)"));
    assert!(has("bool TrySetSelectedIndex(UIElementId element, long? value)"));
    assert!(has("TryClearControl(element, ControlSelectedIndex)"));
    // An empty list is how several keys hold nothing.
    assert!(!has("TryClearControl(element, ControlSelectedKeys)"));
    // Read-only and write-only state get one half.
    assert!(has("TryGetRect(") && !has("TrySetRect("));
    assert!(has("TrySetExpanded(") && !has("TryGetExpanded("));
    // Bind-only state gets no direct control accessor.
    assert!(!has("Class("));
    assert!(!has("StrokeWidth("));
}

#[test]
fn css_names_become_their_csharp_spelling() {
    assert_eq!(pascal_case("display"), "Display");
    assert_eq!(pascal_case("z-index"), "ZIndex");
    assert_eq!(pascal_case("border-top-left-radius"), "BorderTopLeftRadius");
    assert_eq!(pascal_case("row dense"), "RowDense");
}
