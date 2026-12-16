use serde_json::{Value, json};

use super::*;

pub(super) fn no_generics() -> Value {
    json!({"params": [], "where_predicates": []})
}

pub(super) fn unit_struct() -> Value {
    json!({"struct": {"kind": "unit", "generics": no_generics(), "impls": []}})
}

fn no_header() -> Value {
    json!({"is_const": false, "is_unsafe": false, "is_async": false, "abi": "Rust"})
}

pub(super) fn method(has_body: bool) -> Value {
    json!({"function": {
        "sig": {"inputs": [], "output": null, "is_c_variadic": false},
        "generics": no_generics(),
        "header": no_header(),
        "has_body": has_body,
    }})
}

/// An item with no docs and no span.
pub(super) fn item(name: &str, inner: &Value) -> Value {
    json!({
        "name": name,
        "crate_id": 0,
        "span": null,
        "visibility": "public",
        "docs": null,
        "links": {},
        "inner": inner,
    })
}

/// A crate: the root module `name` (id 0) lists `root_items`, and `items` holds
/// the rest of the index.
pub(super) fn named_crate(name: &str, root_items: &[u32], items: Vec<(u32, Value)>, paths: &Value) -> Crate {
    let mut index = serde_json::Map::new();
    index.insert("0".to_string(), item(name, &json!({"module": {"items": root_items}})));
    for (id, item) in items {
        index.insert(id.to_string(), item);
    }
    parse_crate(
        &json!({"format_version": RUSTDOC_FORMAT_VERSION, "root": 0, "index": index, "paths": paths}).to_string(),
    )
    .unwrap()
}

/// A crate called `demo`, whose `items` are `(id, name, crate_id, inner)`.
fn krate(root_items: &[u32], items: &[(u32, &str, u32, Value)]) -> Crate {
    let items = items
        .iter()
        .map(|(id, name, crate_id, inner)| {
            let mut item = item(name, inner);
            item["crate_id"] = json!(crate_id);
            (*id, item)
        })
        .collect();
    named_crate("demo", root_items, items, &json!({}))
}

fn listed(krate: &Crate) -> Vec<(String, String)> {
    let mut listed: Vec<_> = crate_entries(std::slice::from_ref(krate), &[])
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
    let unknown = json!({"primitive": "u8"});
    let kinds = [
        ("Struct", unit_struct(), "struct"),
        (
            "Enum",
            json!({"enum": {"generics": no_generics(), "variants": [], "impls": []}}),
            "enum",
        ),
        (
            "Union",
            json!({"union": {"generics": no_generics(), "fields": [], "impls": []}}),
            "union",
        ),
        (
            "Trait",
            json!({"trait": {
                "is_auto": false,
                "is_unsafe": false,
                "items": [],
                "generics": no_generics(),
                "bounds": [],
                "implementations": [],
            }}),
            "trait",
        ),
        (
            "Alias",
            json!({"type_alias": {"type": unknown, "generics": no_generics()}}),
            "type_alias",
        ),
        ("func", method(true), "function"),
        (
            "CONSTANT",
            json!({"constant": {"type": unknown, "const": {"expr": "1", "value": null}}}),
            "constant",
        ),
        (
            "STATIC",
            json!({"static": {"type": unknown, "is_mutable": false, "is_unsafe": false, "expr": "_"}}),
            "static",
        ),
        ("rules", json!({"macro": "macro_rules! rules {}"}), "macro"),
        ("derive", json!({"proc_macro": {"kind": "derive"}}), "macro"),
    ];
    let mut items: Vec<_> = kinds
        .iter()
        .zip(1u32..)
        .map(|((name, inner, _), id)| (id, *name, 0, inner.clone()))
        .collect();
    items.push((
        100,
        "Impl",
        0,
        json!({"impl": {
            "generics": no_generics(),
            "trait": null,
            "for": unknown,
            "items": [],
            "is_negative": false,
            "is_synthetic": false,
            "blanket_impl": null,
        }}),
    ));
    items.push((101, "Foreign", 0, json!("extern_type")));
    let root: Vec<_> = items.iter().map(|item| item.0).collect();
    let krate = krate(&root, &items);

    let mut expected: Vec<_> = kinds
        .iter()
        .map(|(name, _, kind)| pair(&format!("demo::{name}"), &format!("api/rust/demo/{kind}.{name}.md")))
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
            (3, "Deep", 0, unit_struct()),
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
            (3, "Original", 0, unit_struct()),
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
            (3, "Item", 0, unit_struct()),
        ],
    );
    assert_eq!(listed(&krate), [pair("demo::Item", "api/rust/demo/struct.Item.md")]);
}

#[test]
fn a_glob_of_a_module_lists_its_items_at_the_glob() {
    let krate = krate(
        &[1],
        &[
            (1, "", 0, reexport(Some(2), "private", true)),
            (2, "private", 0, module(&[3])),
            (3, "Item", 0, unit_struct()),
        ],
    );
    assert_eq!(listed(&krate), [pair("demo::Item", "api/rust/demo/struct.Item.md")]);
}

#[test]
fn a_named_reexport_of_a_module_lists_its_items_under_the_new_name() {
    let krate = krate(
        &[1],
        &[
            (1, "public", 0, reexport(Some(2), "public", false)),
            (2, "private", 0, module(&[3])),
            (3, "Item", 0, unit_struct()),
        ],
    );
    assert_eq!(
        listed(&krate),
        [pair("demo::public::Item", "api/rust/demo/public/struct.Item.md")]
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
            (10, "Foreign", 7, unit_struct()),
            (
                11,
                "Choice",
                0,
                json!({"enum": {"generics": no_generics(), "variants": [], "impls": []}}),
            ),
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
            (3, "Item", 0, unit_struct()),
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
            (1, "Descriptor", 0, unit_struct()),
            (2, "api", 0, module(&[3])),
            (3, "Descriptor", 0, unit_struct()),
        ],
    );
    assert_eq!(
        listed(&krate),
        [
            pair("demo::Descriptor", "api/rust/demo/struct.Descriptor.md"),
            pair("demo::api::Descriptor", "api/rust/demo/api/struct.Descriptor.md"),
        ]
    );
}

#[test]
fn a_root_that_is_not_a_module_is_an_error() {
    let index = json!({"0": item("demo", &unit_struct())});
    let krate = parse_crate(
        &json!({"format_version": RUSTDOC_FORMAT_VERSION, "root": 0, "index": index, "paths": {}}).to_string(),
    )
    .unwrap();
    assert!(crate_entries(std::slice::from_ref(&krate), &[]).is_err());
}

#[test]
fn a_doc_link_finds_its_target_in_its_crate_and_in_another() {
    let mut linking = item("Linking", &unit_struct());
    linking["docs"] = json!(
        "[`Local`] [`Field`] [`Other`] [`Foreign`] [`Unresolved`] [not_code] [`Named`] \
               [a](Self::gone) [b](../folder/index.html) [c](https://example.com/d.html)\n\n\
               [`Named`]: crate::Local"
    );
    linking["links"] = json!({
        "`Local`": 2,
        "`Field`": 3,
        "`Other`": 9,
        "`Foreign`": 10,
        "crate::Local": 2,
    });
    let plain = json!({"plain": {"fields": [3], "has_stripped_fields": false}});
    let local = json!({"struct": {"kind": plain, "generics": no_generics(), "impls": []}});
    let demo = named_crate(
        "demo",
        &[1, 2],
        vec![
            (1, linking),
            (2, item("Local", &local)),
            (3, item("x", &json!({"struct_field": {"primitive": "u8"}}))),
        ],
        &json!({
            "9": {"path": ["other", "inner", "Thing"]},
            "10": {"path": ["std", "vec", "Vec"]},
        }),
    );
    let other = named_crate(
        "other",
        &[5],
        vec![(5, item("Thing", &unit_struct()))],
        &json!({"5": {"path": ["other", "inner", "Thing"]}}),
    );

    let entries = crate_entries(&[demo, other], &[]).unwrap();
    let linking = entries.iter().find(|entry| entry.name == "Linking").unwrap();
    assert_eq!(
        linking.content.docs,
        "[`Local`](site-root:/api/rust/demo/struct.Local.html) \
         [`Field`](site-root:/api/rust/demo/struct.Local.html#field.x) \
         [`Other`](site-root:/api/rust/other/struct.Thing.html) \
         `Foreign` \
         `Unresolved` \
         [not_code] \
         [`Named`] \
         a \
         b \
         [c](https://example.com/d.html)\n\n\
         [`Named`]: site-root:/api/rust/demo/struct.Local.html"
    );
}

#[test]
fn the_crates_come_from_the_facade_manifest() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let crates = documented_crates(&workspace_metadata(&root).unwrap()).unwrap();
    assert_eq!(crates.get("acacia").map(String::as_str), Some("acacia"));
    assert_eq!(
        crates.get("acacia-script-rs").map(String::as_str),
        Some("acacia_script_rs")
    );
    assert_eq!(crates.get("acacia-ecs").map(String::as_str), Some("acacia_ecs"));
    assert!(!crates.contains_key("acacia-dev-docs"));
}

fn script_crate(uses: &[(u32, &str, u32)]) -> Crate {
    let ids: Vec<u32> = uses.iter().map(|(id, ..)| *id).collect();
    let items = uses
        .iter()
        .map(|(id, name, target)| (*id, item(name, &reexport(Some(*target), name, false))))
        .collect();
    named_crate(
        SCRIPT_LIB,
        &ids,
        items,
        &json!({"10": {"path": ["host", "inner", "Thing"]}, "11": {"path": ["host", "inner", "Gone"]}}),
    )
}

#[test]
fn the_script_crate_lists_the_items_it_reexports_from_a_source_crate() {
    let script = script_crate(&[(1, "Thing", 10)]);
    let host = named_crate(
        "host",
        &[],
        vec![(5, item("Thing", &unit_struct()))],
        &json!({"5": {"path": ["host", "inner", "Thing"]}}),
    );
    let entries = crate_entries(&[script], &[host]).unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.page.as_str()))
            .collect::<Vec<_>>(),
        [("acacia_script_rs::Thing", "api/rust/acacia_script_rs/struct.Thing.md")]
    );
}

#[test]
fn a_script_reexport_no_source_crate_defines_is_an_error() {
    let script = script_crate(&[(1, "Gone", 11)]);
    let error = crate_entries(&[script], &[]).unwrap_err();
    assert!(error.contains("host::inner::Gone"), "{error}");
}
