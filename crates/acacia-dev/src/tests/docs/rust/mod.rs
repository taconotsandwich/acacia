use serde_json::{json, Value};

use super::*;

/// A crate: the root module `demo` (id 0) lists `root_items`, and `items` holds
/// the rest of the index as `(id, name, crate_id, inner)`.
fn krate(root_items: &[u32], items: &[(u32, &str, u32, Value)]) -> Crate {
    let mut index = serde_json::Map::new();
    index.insert(
        "0".to_string(),
        json!({"name": "demo", "crate_id": 0, "inner": {"module": {"items": root_items}}}),
    );
    for (id, name, crate_id, inner) in items {
        index.insert(
            id.to_string(),
            json!({"name": name, "crate_id": crate_id, "inner": inner}),
        );
    }
    parse_crate(
        &json!({"format_version": RUSTDOC_FORMAT_VERSION, "root": 0, "index": index}).to_string(),
    )
    .unwrap()
}

fn listed(krate: &Crate) -> Vec<(String, String)> {
    let mut listed: Vec<_> = crate_entries(krate)
        .unwrap()
        .into_iter()
        .map(|entry| (entry.path, entry.page))
        .collect();
    listed.sort();
    listed
}

fn pair(path: &str, page: &str) -> (String, String) {
    (path.to_string(), page.to_string())
}

fn module(items: &[u32]) -> Value {
    json!({"module": {"items": items}})
}

fn reexport(id: Option<u32>, name: &str, is_glob: bool) -> Value {
    json!({"use": {"id": id, "name": name, "is_glob": is_glob, "source": "x"}})
}

#[test]
fn a_changed_format_reports_itself() {
    let error = parse_crate(r#"{"format_version": 62, "root": "renamed"}"#).unwrap_err();
    assert!(error.contains("rustdoc JSON format 62"), "{error}");
    assert!(error.contains("RUSTDOC_FORMAT_VERSION"), "{error}");
}

#[test]
fn every_kind_of_public_item_gets_a_page_and_the_rest_do_not() {
    let kinds = [
        ("Struct", "struct", "struct"),
        ("Enum", "enum", "enum"),
        ("Union", "union", "union"),
        ("Trait", "trait", "trait"),
        ("Alias", "type_alias", "type_alias"),
        ("func", "function", "function"),
        ("CONSTANT", "constant", "constant"),
        ("STATIC", "static", "static"),
        ("rules", "macro", "macro"),
        ("derive", "proc_macro", "macro"),
    ];
    let mut items: Vec<_> = kinds
        .iter()
        .zip(1u32..)
        .map(|((name, tag, _), id)| (id, *name, 0, json!({ *tag: {"x": 1} })))
        .collect();
    items.push((100, "Impl", 0, json!({"impl": {"x": 1}})));
    items.push((101, "Foreign", 0, json!("extern_type")));
    let root: Vec<_> = items.iter().map(|item| item.0).collect();
    let krate = krate(&root, &items);

    let mut expected: Vec<_> = kinds
        .iter()
        .map(|(name, _, kind)| {
            pair(
                &format!("demo::{name}"),
                &format!("api/rust/demo/{kind}.{name}.md"),
            )
        })
        .collect();
    expected.sort();
    assert_eq!(listed(&krate), expected);
}

#[test]
fn items_in_public_modules_carry_their_module_path() {
    let krate = krate(
        &[1],
        &[
            (1, "outer", 0, module(&[2])),
            (2, "inner", 0, module(&[3])),
            (3, "Deep", 0, json!({"struct": {}})),
        ],
    );
    assert_eq!(
        listed(&krate),
        [pair(
            "demo::outer::inner::Deep",
            "api/rust/demo/outer/inner/struct.Deep.md"
        )]
    );
}

#[test]
fn a_reexport_lists_an_item_of_a_private_module_at_the_public_path() {
    // Module 2 is private, so no public module lists it.
    let krate = krate(
        &[1],
        &[
            (1, "Renamed", 0, reexport(Some(3), "Renamed", false)),
            (3, "Original", 0, json!({"struct": {}})),
        ],
    );
    assert_eq!(
        listed(&krate),
        [pair("demo::Renamed", "api/rust/demo/struct.Renamed.md")]
    );
}

#[test]
fn an_item_reachable_twice_is_listed_once_at_its_shortest_path() {
    let krate = krate(
        &[1, 2],
        &[
            (1, "deep", 0, module(&[3])),
            (2, "Item", 0, reexport(Some(3), "Item", false)),
            (3, "Item", 0, json!({"struct": {}})),
        ],
    );
    assert_eq!(
        listed(&krate),
        [pair("demo::Item", "api/rust/demo/struct.Item.md")]
    );
}

#[test]
fn a_glob_of_a_module_lists_its_items_at_the_glob() {
    let krate = krate(
        &[1],
        &[
            (1, "", 0, reexport(Some(2), "private", true)),
            (2, "private", 0, module(&[3])),
            (3, "Item", 0, json!({"struct": {}})),
        ],
    );
    assert_eq!(
        listed(&krate),
        [pair("demo::Item", "api/rust/demo/struct.Item.md")]
    );
}

#[test]
fn a_named_reexport_of_a_module_lists_its_items_under_the_new_name() {
    let krate = krate(
        &[1],
        &[
            (1, "public", 0, reexport(Some(2), "public", false)),
            (2, "private", 0, module(&[3])),
            (3, "Item", 0, json!({"struct": {}})),
        ],
    );
    assert_eq!(
        listed(&krate),
        [pair(
            "demo::public::Item",
            "api/rust/demo/public/struct.Item.md"
        )]
    );
}

#[test]
fn reexports_of_other_crates_and_of_enum_variants_get_no_page() {
    let krate = krate(
        &[1, 2, 3],
        &[
            (1, "Foreign", 0, reexport(Some(10), "Foreign", false)),
            (2, "Unresolved", 0, reexport(None, "Unresolved", false)),
            (3, "", 0, reexport(Some(11), "Choice", true)),
            (10, "Foreign", 7, json!({"struct": {}})),
            (11, "Choice", 0, json!({"enum": {}})),
        ],
    );
    assert_eq!(listed(&krate), []);
}

#[test]
fn a_module_cycle_ends() {
    let krate = krate(
        &[1],
        &[
            (1, "a", 0, module(&[2, 3])),
            (2, "back", 0, reexport(Some(1), "back", false)),
            (3, "Item", 0, json!({"struct": {}})),
        ],
    );
    assert_eq!(
        listed(&krate),
        [pair("demo::a::Item", "api/rust/demo/a/struct.Item.md")]
    );
}

#[test]
fn the_same_name_in_two_modules_gets_two_pages() {
    let krate = krate(
        &[1, 2],
        &[
            (1, "Descriptor", 0, json!({"struct": {}})),
            (2, "api", 0, module(&[3])),
            (3, "Descriptor", 0, json!({"struct": {}})),
        ],
    );
    assert_eq!(
        listed(&krate),
        [
            pair("demo::Descriptor", "api/rust/demo/struct.Descriptor.md"),
            pair(
                "demo::api::Descriptor",
                "api/rust/demo/api/struct.Descriptor.md"
            ),
        ]
    );
}

#[test]
fn a_root_that_is_not_a_module_is_an_error() {
    let index = json!({"0": {"name": "demo", "crate_id": 0, "inner": {"struct": {}}}});
    let krate = parse_crate(
        &json!({"format_version": RUSTDOC_FORMAT_VERSION, "root": 0, "index": index}).to_string(),
    )
    .unwrap();
    assert!(crate_entries(&krate).is_err());
}

#[test]
fn the_crates_come_from_the_facade_manifest() {
    let root = crate::workspace_root().unwrap();
    let crates = documented_crates(&workspace_metadata(&root).unwrap()).unwrap();
    assert_eq!(crates.get("acacia").map(String::as_str), Some("acacia"));
    assert_eq!(
        crates.get("acacia-script-rs").map(String::as_str),
        Some("acacia_script_rs")
    );
    assert_eq!(
        crates.get("acacia-ecs").map(String::as_str),
        Some("acacia_ecs")
    );
    assert!(!crates.contains_key("acacia-dev"));
}
