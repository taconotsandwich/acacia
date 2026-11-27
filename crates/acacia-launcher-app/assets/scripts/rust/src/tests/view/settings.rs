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
    let field = |input: &std::path::Path| root_field(input.to_str().unwrap(), &current);
    let cases = [
        (
            root_field("", &current),
            false,
            true,
            "Enter the folder new projects go in",
        ),
        (
            root_field("  ", &current),
            false,
            true,
            "Enter the folder new projects go in",
        ),
        (
            field(&directory.path().join("gone")),
            false,
            true,
            "No folder at this path",
        ),
        (field(&file), false, true, "This path is a file, not a folder"),
        (field(&current), true, false, "New projects are created here"),
        (field(&other), true, true, "Apply to create new projects here"),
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
