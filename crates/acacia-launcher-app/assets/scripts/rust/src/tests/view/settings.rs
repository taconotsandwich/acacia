use std::fs;

use super::*;

#[test]
fn root_field_takes_only_an_existing_folder() {
    let directory = tempfile::tempdir().unwrap();
    let current = directory.path().join("current");
    let other = directory.path().join("other");
    let file = directory.path().join("file");
    fs::create_dir(&current).unwrap();
    fs::create_dir(&other).unwrap();
    fs::write(&file, "").unwrap();
    for (row, things) in [(&PROJECTS, "projects"), (&PACKAGES, "packages")] {
        let field = |input: &std::path::Path| root_field(input.to_str().unwrap(), &current, row);
        let cases = [
            (
                root_field("", &current, row),
                false,
                true,
                format!("Enter the folder new {things} go in"),
            ),
            (
                root_field("  ", &current, row),
                false,
                true,
                format!("Enter the folder new {things} go in"),
            ),
            (
                field(&directory.path().join("gone")),
                false,
                true,
                "No folder at this path".to_owned(),
            ),
            (
                field(&file),
                false,
                true,
                "This path is a file, not a folder".to_owned(),
            ),
            (field(&current), true, false, format!("New {things} are created here")),
            (field(&other), true, true, format!("Apply to create new {things} here")),
        ];
        for (field, usable, changed, caption) in cases {
            assert_eq!(
                field,
                RootField {
                    usable,
                    changed,
                    caption
                }
            );
        }
    }
}

/// The first package made in the packages folder makes the folder, so the
/// one in use may be missing; the project list is read from the projects
/// folder, so a missing one is refused.
#[test]
fn only_the_packages_folder_in_use_may_be_missing() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing");
    let typed = missing.to_str().unwrap();
    assert_eq!(
        root_field(typed, &missing, &PACKAGES),
        RootField {
            usable: true,
            changed: false,
            caption: "New packages are created here; the first one makes the folder".to_owned(),
        }
    );
    assert_eq!(
        root_field(typed, &missing, &PROJECTS),
        RootField {
            usable: false,
            changed: true,
            caption: "No folder at this path".to_owned(),
        }
    );
    let other = directory.path().join("other");
    assert_eq!(
        root_field(other.to_str().unwrap(), &missing, &PACKAGES).caption,
        "No folder at this path"
    );
}
