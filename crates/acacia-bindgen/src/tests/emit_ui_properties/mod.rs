//! The committed C# enums are checked against a fresh emission, and every
//! identifier in them is the registry's own.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_ui_style::{keyword_identity, keyword_spellings, longhands};

use super::{
    CSHARP_KEYWORD_IDS_PATH, CSHARP_PROPERTY_IDS_PATH, emit_csharp_property_surfaces, pascal_case,
};
use crate::api_sources::workspace_root;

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

    let committed =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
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
         regenerate with: {UPDATE}=1 cargo test -p acacia-bindgen",
        path.display(),
        difference + 1,
        emitted_lines.get(difference).unwrap_or(&"<end of file>"),
        committed_lines.get(difference).unwrap_or(&"<end of file>"),
    );
}

/// The enum carries the registry's identifiers, in the registry's order, and
/// nothing else. `acacia-ui-style`'s
/// `longhand_ids_are_pinned_so_inserting_a_property_renumbers_nothing` pins the
/// registry itself row for row, so this closes the loop from the managed
/// surface back to that pinned table; the managed half of the same lock is
/// `UIPresentationApiValidationTests.PropertyIdsPinTheEngineNumbering`.
#[test]
fn the_enum_carries_the_registry_identifiers() {
    let registry: Vec<(u32, String)> = longhands()
        .iter()
        .map(|row| (row.id().get(), pascal_case(row.name())))
        .collect();
    assert!(!registry.is_empty());
    assert_eq!(members(&emitted(CSHARP_PROPERTY_IDS_PATH)), registry);
}

/// The keyword enum carries one member per spelling the registry accepts,
/// numbered by the spelling rather than by the property, so managed code names
/// `None` once and the engine decides which properties take it.
#[test]
fn the_keyword_enum_carries_one_member_per_spelling() {
    let spellings: Vec<(u32, String)> = keyword_spellings()
        .into_iter()
        .map(|spelling| (keyword_identity(spelling).get(), pascal_case(spelling)))
        .collect();
    assert!(!spellings.is_empty());
    assert_eq!(members(&emitted(CSHARP_KEYWORD_IDS_PATH)), spellings);
}

/// The committed file is read back as well as emitted, so an enum edited by
/// hand cannot pass while the generator is correct.
#[test]
fn the_committed_enum_agrees_with_the_registry_identifiers() {
    let committed =
        fs::read_to_string(committed_path(CSHARP_PROPERTY_IDS_PATH)).expect("read the enum");
    let ids: Vec<u32> = longhands().iter().map(|row| row.id().get()).collect();
    assert_eq!(
        members(&committed)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        ids
    );
}

#[test]
fn css_names_become_their_csharp_spelling() {
    assert_eq!(pascal_case("display"), "Display");
    assert_eq!(pascal_case("z-index"), "ZIndex");
    assert_eq!(pascal_case("border-top-left-radius"), "BorderTopLeftRadius");
    assert_eq!(pascal_case("row dense"), "RowDense");
}
