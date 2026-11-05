use serde_json::{Value, json};

use super::super::tests::{item, method, named_crate, no_generics};
use super::*;

fn page(krate: &Crate, id: u32) -> Content {
    let item = &krate.index[&id];
    let sections = plan_sections(krate, item);
    let (local, by_path) = (HashMap::new(), HashMap::new());
    let links = Links {
        local: &local,
        by_path: &by_path,
        paths: &krate.paths,
    };
    content(krate, item, &sections, &links)
}

/// Each section as its heading and its members' anchors.
fn outline(content: &Content) -> Vec<(&str, Vec<&str>)> {
    content
        .sections
        .iter()
        .map(|section| {
            let anchors = section.members.iter().map(|m| m.anchor.as_str()).collect();
            (section.heading.as_str(), anchors)
        })
        .collect()
}

fn lists(content: &Content) -> Vec<(&str, Vec<&str>)> {
    content
        .lists
        .iter()
        .map(|list| {
            let names = list.names.iter().map(String::as_str).collect();
            (list.heading.as_str(), names)
        })
        .collect()
}

fn named(name: &str) -> Value {
    json!({"resolved_path": {"path": name, "id": 1, "args": null}})
}

fn trait_of(name: &str) -> Value {
    json!({"path": name, "id": 1, "args": null})
}

/// `impl Trait for Foo`, or `impl Foo` when `of` is null.
fn an_impl(of: &Value, items: &[u32]) -> Value {
    json!({"impl": {
        "generics": no_generics(),
        "trait": of,
        "for": named("Foo"),
        "items": items,
        "is_negative": false,
        "is_synthetic": false,
        "blanket_impl": null,
    }})
}

fn at_line(mut item: Value, line: u32) -> Value {
    item["span"] = json!({"filename": "a.rs", "begin": [line, 0], "end": [line, 0]});
    item
}

fn plain_struct(fields: &[u32], impls: &[u32]) -> Value {
    json!({"struct": {
        "kind": {"plain": {"fields": fields, "has_stripped_fields": false}},
        "generics": no_generics(),
        "impls": impls,
    }})
}

#[test]
fn a_struct_lists_fields_then_what_its_impls_add_in_source_order() {
    let field = json!({"struct_field": {"primitive": "u8"}});
    let constant = json!({"assoc_const": {"type": {"primitive": "u8"}, "value": "1"}});
    let krate = named_crate(
        "demo",
        &[1],
        vec![
            (1, item("Foo", &plain_struct(&[2], &[10, 11]))),
            (2, item("x", &field)),
            (10, at_line(item("", &an_impl(&json!(null), &[20, 21])), 20)),
            (11, at_line(item("", &an_impl(&json!(null), &[22, 23])), 10)),
            (20, item("later", &method(true))),
            (21, item("twice", &method(true))),
            (22, item("twice", &method(true))),
            (23, item("LIMIT", &constant)),
        ],
        &json!({}),
    );
    assert_eq!(
        outline(&page(&krate, 1)),
        [
            ("Fields", vec!["field.x"]),
            ("Associated constants", vec!["assoc_const.LIMIT"]),
            ("Associated types", vec![]),
            (
                "Methods",
                vec!["method.twice", "method.later", "method.twice-1"]
            ),
        ]
    );
}

#[test]
fn tuple_fields_are_named_by_position_and_stripped_ones_are_left_out() {
    let field = json!({"struct_field": {"primitive": "u8"}});
    let tuple = json!({"struct": {
        "kind": {"tuple": [null, 2]},
        "generics": no_generics(),
        "impls": [],
    }});
    let krate = named_crate(
        "demo",
        &[1],
        vec![(1, item("Foo", &tuple)), (2, item("1", &field))],
        &json!({}),
    );
    assert_eq!(outline(&page(&krate, 1))[0], ("Fields", vec!["field.1"]));
}

#[test]
fn a_method_of_a_generic_impl_keeps_the_impl_it_came_from() {
    let mut generic = an_impl(&json!(null), &[20]);
    generic["impl"]["for"] = json!({"resolved_path": {
        "path": "Foo",
        "id": 1,
        "args": {"angle_bracketed": {"args": [{"type": {"primitive": "u8"}}], "constraints": []}},
    }});
    let krate = named_crate(
        "demo",
        &[1],
        vec![
            (1, item("Foo", &plain_struct(&[], &[10]))),
            (10, item("", &generic)),
            (20, item("get", &method(true))),
        ],
        &json!({}),
    );
    let content = page(&krate, 1);
    let methods = content.sections.iter().find(|s| s.heading == "Methods");
    assert_eq!(
        methods.unwrap().members[0].signature,
        "impl Foo<u8>\npub fn get()"
    );
}

#[test]
fn only_written_trait_impls_are_listed_once_each() {
    let mut synthetic = an_impl(&trait_of("Send"), &[]);
    synthetic["impl"]["is_synthetic"] = json!(true);
    let mut blanket = an_impl(&trait_of("Into"), &[]);
    blanket["impl"]["blanket_impl"] = json!({"generic": "T"});
    let mut negative = an_impl(&trait_of("Sync"), &[]);
    negative["impl"]["is_negative"] = json!(true);
    let krate = named_crate(
        "demo",
        &[1],
        vec![
            (
                1,
                item("Foo", &plain_struct(&[], &[10, 11, 12, 13, 14, 15])),
            ),
            (10, item("", &an_impl(&trait_of("Debug"), &[]))),
            (11, item("", &an_impl(&trait_of("Clone"), &[]))),
            (12, item("", &an_impl(&trait_of("Clone"), &[]))),
            (13, item("", &synthetic)),
            (14, item("", &blanket)),
            (15, item("", &negative)),
        ],
        &json!({}),
    );
    assert_eq!(
        lists(&page(&krate, 1)),
        [("Trait implementations", vec!["Clone", "Debug"])]
    );
}

#[test]
fn a_trait_splits_its_methods_and_lists_its_implementors() {
    let body = json!({"trait": {
        "is_auto": false,
        "is_unsafe": false,
        "items": [2, 3, 4, 5],
        "generics": no_generics(),
        "bounds": [],
        "implementations": [10],
    }});
    let assoc_type = json!({"assoc_type": {"generics": no_generics(), "bounds": [], "type": null}});
    let assoc_const = json!({"assoc_const": {"type": {"primitive": "u8"}, "value": null}});
    let krate = named_crate(
        "demo",
        &[1],
        vec![
            (1, item("Shape", &body)),
            (2, item("area", &method(false))),
            (3, item("name", &method(true))),
            (4, item("Unit", &assoc_type)),
            (5, item("SIDES", &assoc_const)),
            (10, item("", &an_impl(&trait_of("Shape"), &[]))),
        ],
        &json!({}),
    );
    let content = page(&krate, 1);
    assert_eq!(
        outline(&content),
        [
            ("Associated types", vec!["assoc_type.Unit"]),
            ("Associated constants", vec!["assoc_const.SIDES"]),
            ("Required methods", vec!["method.area"]),
            ("Provided methods", vec!["method.name"]),
        ]
    );
    assert_eq!(lists(&content), [("Implementors", vec!["Foo"])]);
}

#[test]
fn a_struct_variants_field_docs_follow_its_own() {
    let body = json!({"enum": {"generics": no_generics(), "variants": [2, 3], "impls": []}});
    let mut variant = item(
        "Moved",
        &json!({"variant": {
            "kind": {"struct": {"fields": [4, 5], "has_stripped_fields": false}},
            "discriminant": null,
        }}),
    );
    variant["docs"] = json!("It moved.");
    let mut field = item("x", &json!({"struct_field": {"primitive": "u8"}}));
    field["docs"] = json!("How far.\nIn metres.");
    let plain = json!({"variant": {"kind": "plain", "discriminant": null}});
    let krate = named_crate(
        "demo",
        &[1],
        vec![
            (1, item("Foo", &body)),
            (2, variant),
            (3, item("Stopped", &plain)),
            (4, field),
            (5, item("y", &json!({"struct_field": {"primitive": "u8"}}))),
        ],
        &json!({}),
    );
    let content = page(&krate, 1);
    let variants = &content.sections[0].members;
    assert_eq!(
        variants[0].docs,
        "It moved.\n\n- `x`: How far.\n  In metres."
    );
    assert_eq!(variants[1].docs, "");
}

#[test]
fn a_function_has_no_members() {
    let krate = named_crate(
        "demo",
        &[1],
        vec![(1, item("run", &method(true)))],
        &json!({}),
    );
    let content = page(&krate, 1);
    assert_eq!(content.signature, "pub fn run()");
    assert!(content.sections.is_empty());
    assert!(content.lists.is_empty());
}
