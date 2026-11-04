use std::path::PathBuf;

use super::{super::Language, *};

fn entry(language: Language, group: &str, name: &str, path: &str, page: &str) -> Entry {
    Entry {
        language,
        group: group.to_string(),
        name: name.to_string(),
        kind: "type_alias".to_string(),
        path: path.to_string(),
        page: page.to_string(),
    }
}

fn csharp(path: &str, page: &str) -> Entry {
    entry(Language::CSharp, "A.B", path, &format!("A.B.{path}"), page)
}

fn temporary_source() -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "acacia-docs-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_case_only_page_clash_fails_the_build() {
    let error = check_pages(&[
        csharp("Foo", "api/csharp/A.B/Foo.md"),
        csharp("foo", "api/csharp/A.B/foo.md"),
    ])
    .unwrap_err();
    assert!(error.contains("`A.B.Foo` and `A.B.foo`"), "{error}");
}

#[test]
fn groups_folding_to_one_page_fail_the_build() {
    let error = check_pages(&[
        entry(
            Language::CSharp,
            "A.Io",
            "X",
            "A.Io.X",
            "api/csharp/A.Io/X.md",
        ),
        entry(
            Language::CSharp,
            "A.IO",
            "Y",
            "A.IO.Y",
            "api/csharp/A.IO/Y.md",
        ),
    ])
    .unwrap_err();
    assert!(error.contains("`A.Io` and `A.IO`"), "{error}");
}

#[test]
fn entries_of_one_group_share_its_page_without_a_clash() {
    assert_eq!(
        check_pages(&[
            csharp("Foo", "api/csharp/A.B/Foo.md"),
            csharp("Bar", "api/csharp/A.B/Bar.md"),
        ]),
        Ok(())
    );
}

#[test]
fn a_page_names_what_it_documents() {
    let page = render_page(&entry(
        Language::Rust,
        "acacia_ecs",
        "Id",
        "acacia_ecs::world::Id",
        "api/rust/acacia_ecs/world/type_alias.Id.md",
    ));
    assert!(page.starts_with("# `Id`\n"), "{page}");
    assert!(page.contains("- Kind: type alias\n"), "{page}");
    assert!(page.contains("- Crate: `acacia_ecs`\n"), "{page}");
    assert!(page.contains("- Path: `acacia_ecs::world::Id`\n"), "{page}");
}

#[test]
fn the_sidebar_lists_each_language_and_group_once_with_relative_labels() {
    let summary = render_summary(&[
        csharp("Outer<T>.Inner", "api/csharp/A.B/Outer-1.Inner.md"),
        csharp("Plain", "api/csharp/A.B/Plain.md"),
        entry(
            Language::Rust,
            "acacia_ecs",
            "Id",
            "acacia_ecs::world::Id",
            "api/rust/acacia_ecs/world/type_alias.Id.md",
        ),
    ]);
    assert_eq!(
        summary,
        "# Summary\n\n[Engine API](index.md)\n\n\
         # C#\n\n\
         - [`A.B`](api/csharp/A.B.md)\n\
         \x20 - [`Outer<T>.Inner`](api/csharp/A.B/Outer-1.Inner.md)\n\
         \x20 - [`Plain`](api/csharp/A.B/Plain.md)\n\n\
         # Rust\n\n\
         - [`acacia_ecs`](api/rust/acacia_ecs.md)\n\
         \x20 - [`world::Id`](api/rust/acacia_ecs/world/type_alias.Id.md)\n"
    );
}

#[test]
fn a_group_prefix_without_its_separator_is_not_stripped() {
    let entry = entry(
        Language::CSharp,
        "global",
        "globalFoo",
        "globalFoo",
        "api/csharp/global/globalFoo.md",
    );
    assert_eq!(label(&entry), "globalFoo");
}

#[test]
fn writing_replaces_old_pages_and_leaves_the_rest_of_the_source() {
    let source = temporary_source();
    fs::write(source.join("index.md"), "kept").unwrap();
    write_file(&source.join("api/csharp/Old/Gone.md"), "stale").unwrap();

    write_site(&source, vec![csharp("Foo", "api/csharp/A.B/Foo.md")]).unwrap();

    assert_eq!(fs::read_to_string(source.join("index.md")).unwrap(), "kept");
    assert!(!source.join("api/csharp/Old").exists());
    assert!(source.join("api/csharp/A.B/Foo.md").is_file());
    assert!(source.join("api/csharp/A.B.md").is_file());
    assert!(source.join("SUMMARY.md").is_file());
    fs::remove_dir_all(&source).unwrap();
}

#[test]
fn a_clash_leaves_the_previous_site_in_place() {
    let source = temporary_source();
    write_file(&source.join("api/csharp/Old/Kept.md"), "previous").unwrap();

    let clash = vec![
        csharp("Foo", "api/csharp/A.B/Foo.md"),
        csharp("foo", "api/csharp/A.B/foo.md"),
    ];
    assert!(write_site(&source, clash).is_err());

    assert!(source.join("api/csharp/Old/Kept.md").is_file());
    fs::remove_dir_all(&source).unwrap();
}
