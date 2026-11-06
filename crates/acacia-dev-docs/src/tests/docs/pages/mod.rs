use std::path::PathBuf;

use super::*;
use crate::docs::{Content, Member, NameList, Section};

fn entry(language: Language, group: &str, name: &str, path: &str, page: &str) -> Entry {
    Entry {
        language,
        group: group.to_string(),
        name: name.to_string(),
        kind: "type_alias".to_string(),
        path: path.to_string(),
        page: page.to_string(),
        content: Content::default(),
    }
}

fn csharp(path: &str, page: &str) -> Entry {
    entry(Language::CSharp, "A.B", path, &format!("A.B.{path}"), page)
}

fn of_kind(kind: &str, name: &str) -> Entry {
    let mut listed = csharp(name, &format!("api/csharp/A.B/{name}.md"));
    listed.kind = kind.to_string();
    listed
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
    assert_eq!(
        page,
        "<span class=\"api-crumbs\">[Rust](../../../../api/rust.md) / \
         [acacia_ecs](../../../../api/rust/acacia_ecs.md)</span>\n\n\
         # `Id`\n\n\
         <span class=\"api-kind\">type alias</span> `acacia_ecs::world::Id`\n"
    );
}

fn with_members() -> Entry {
    let mut entry = entry(
        Language::Rust,
        "acacia_ecs",
        "World",
        "acacia_ecs::World",
        "api/rust/acacia_ecs/struct.World.md",
    );
    entry.content = Content {
        signature: "pub struct World".to_string(),
        docs: "Holds entities.\n\n# Safety\n\nCareful.".to_string(),
        sections: vec![
            Section {
                heading: "Fields".to_string(),
                members: Vec::new(),
            },
            Section {
                heading: "Methods".to_string(),
                members: vec![Member {
                    label: "spawn".to_string(),
                    anchor: "method.spawn".to_string(),
                    signature: "pub fn spawn(&mut self)".to_string(),
                    docs: "Adds one.\n\n# Panics\n\nWhen full.".to_string(),
                }],
            },
        ],
        lists: vec![
            NameList {
                heading: "Implementors".to_string(),
                names: Vec::new(),
            },
            NameList {
                heading: "Trait implementations".to_string(),
                names: vec!["Clone".to_string(), "From<u32>".to_string()],
            },
        ],
    };
    entry
}

#[test]
fn a_page_lists_its_members_and_leaves_out_what_is_empty() {
    let page = render_page(&with_members());
    let body = page.split_once("`acacia_ecs::World`\n").unwrap().1;
    assert_eq!(
        body,
        "\n```rust\npub struct World\n```\n\n\
         Holds entities.\n\n## Safety\n\nCareful.\n\n\
         ## Methods\n\n\
         ### `spawn` {#method.spawn}\n\n\
         ```rust\npub fn spawn(&mut self)\n```\n\n\
         Adds one.\n\n#### Panics\n\nWhen full.\n\n\
         ## Trait implementations\n\n`Clone`, `From<u32>`\n"
    );
}

#[test]
fn a_link_to_the_site_is_relative_to_the_page_it_is_on() {
    let mut entry = with_members();
    entry.content.docs = format!("See [`Other`]({SITE_ROOT}api/rust/x/struct.Other.html#field.a).");
    entry.content.sections[1].members[0].docs =
        format!("<a href=\"{SITE_ROOT}api/csharp/A/B.html\">B</a>");

    let page = render_page(&entry);

    assert!(
        page.contains("See [`Other`](../../../api/rust/x/struct.Other.html#field.a)."),
        "{page}"
    );
    assert!(
        page.contains("<a href=\"../../../api/csharp/A/B.html\">B</a>"),
        "{page}"
    );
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
         [C#](api/csharp.md)\n\n\
         [Rust](api/rust.md)\n\n\
         # Namespaces\n\n\
         - [`A.B`](api/csharp/A.B.md)\n\
         \x20 - [`Outer<T>.Inner`](api/csharp/A.B/Outer-1.Inner.md)\n\
         \x20 - [`Plain`](api/csharp/A.B/Plain.md)\n\n\
         # Engine crates\n\n\
         - [`acacia_ecs`](api/rust/acacia_ecs.md)\n\
         \x20 - [`world::Id`](api/rust/acacia_ecs/world/type_alias.Id.md)\n"
    );
}

#[test]
fn only_a_group_past_the_limit_splits_its_sidebar_list_by_kind() {
    let group = |count: usize| {
        (0..count)
            .map(|index| of_kind("class", &format!("T{index}")))
            .collect::<Vec<_>>()
    };

    let at_limit = render_summary(&group(KIND_FOLDER_MIN));
    assert!(!at_limit.contains("[Classes]()"), "{at_limit}");

    let past_limit = render_summary(&group(KIND_FOLDER_MIN + 1));
    assert!(
        past_limit.contains("  - [Classes]()\n    - [`T0`](api/csharp/A.B/T0.md)\n"),
        "{past_limit}"
    );
}

#[test]
fn a_group_page_lists_its_entries_in_kind_order_with_unknown_kinds_last() {
    let page = render_group(&[
        of_kind("widget", "Alpha"),
        of_kind("struct", "Beta"),
        of_kind("class", "Gamma"),
    ]);
    assert_eq!(
        page,
        "# `A.B`\n\nC# namespace, 3 APIs.\n\n\
         ## Classes\n\n- [`Gamma`](A.B/Gamma.md)\n\n\
         ## Structs\n\n- [`Beta`](A.B/Beta.md)\n\n\
         ## widget\n\n- [`Alpha`](A.B/Alpha.md)\n"
    );
}

#[test]
fn the_script_crate_comes_ahead_of_the_engine_crates() {
    let source = temporary_source();
    let item = |group: &str| {
        entry(
            Language::Rust,
            group,
            "Id",
            &format!("{group}::Id"),
            &format!("api/rust/{group}/type_alias.Id.md"),
        )
    };

    write_site(&source, vec![item("acacia_ecs"), item(SCRIPT_LIB)]).unwrap();

    assert_eq!(
        fs::read_to_string(source.join("api/rust.md")).unwrap(),
        "# Rust\n\n2 APIs.\n\n\
         ## Script API\n\n- [`acacia_script_rs`](rust/acacia_script_rs.md): 1\n\n\
         ## Engine crates\n\n- [`acacia_ecs`](rust/acacia_ecs.md): 1\n"
    );
    let summary = fs::read_to_string(source.join("SUMMARY.md")).unwrap();
    let script = summary.find("# Script API").unwrap();
    assert!(
        script < summary.find("# Engine crates").unwrap(),
        "{summary}"
    );
    fs::remove_dir_all(&source).unwrap();
}

#[test]
fn a_namespace_label_drops_the_shared_root() {
    assert_eq!(group_label("Acacia.Engine"), "Engine");
    assert_eq!(group_label("Acacia.Engine.UI"), "UI");
    assert_eq!(group_label("Acacia.EngineTools"), "Acacia.EngineTools");
    assert_eq!(group_label("acacia_ecs"), "acacia_ecs");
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
    assert!(source.join("api/csharp.md").is_file());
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

#[test]
fn neighboring_languages_each_start_their_own_sidebar_part() {
    let entries = [
        entry(Language::Html, "a", "a", "<a>", "api/html/a/element.a.md"),
        entry(Language::Css, "b", "b", "b", "api/css/b/property.b.md"),
    ];
    let summary = render_summary(&entries);
    for entry in &entries {
        assert!(summary.contains(&format!("\n# {}\n", part(entry))));
    }
    assert_ne!(part(&entries[0]), part(&entries[1]));
}
