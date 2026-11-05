use serde_json::{json, Value};

use super::super::tests::{item, method, no_generics, unit_struct};
use super::*;

fn prim(name: &str) -> Value {
    json!({"primitive": name})
}

fn generic(name: &str) -> Value {
    json!({"generic": name})
}

fn trait_path(name: &str) -> Value {
    json!({"path": name, "id": 1, "args": null})
}

fn named(name: &str) -> Value {
    json!({"resolved_path": trait_path(name)})
}

fn with_args(name: &str, args: Value) -> Value {
    json!({"resolved_path": {"path": name, "id": 1, "args": args}})
}

fn angle(args: &[Value]) -> Value {
    let args: Vec<Value> = args.iter().map(|arg| json!({ "type": arg })).collect();
    json!({"angle_bracketed": {"args": args, "constraints": []}})
}

fn borrowed(lifetime: Option<&str>, is_mutable: bool, ty: &Value) -> Value {
    json!({"borrowed_ref": {"lifetime": lifetime, "is_mutable": is_mutable, "type": ty}})
}

fn bound(name: &str) -> Value {
    json!({"trait_bound": {"trait": trait_path(name), "generic_params": [], "modifier": "none"}})
}

fn dyn_trait(names: &[&str], lifetime: Option<&str>) -> Value {
    let traits: Vec<Value> = names
        .iter()
        .map(|name| json!({"trait": trait_path(name), "generic_params": []}))
        .collect();
    json!({"dyn_trait": {"traits": traits, "lifetime": lifetime}})
}

fn type_param(name: &str, bounds: &[Value], default: Option<&Value>, is_synthetic: bool) -> Value {
    json!({"name": name, "kind": {"type": {
        "bounds": bounds,
        "default": default,
        "is_synthetic": is_synthetic,
    }}})
}

fn lifetime_param(name: &str) -> Value {
    json!({"name": name, "kind": {"lifetime": {"outlives": []}}})
}

fn no_krate() -> Crate {
    serde_json::from_value(json!({"root": 0, "index": {}, "paths": {}})).unwrap()
}

/// What an item of this kind called `Name` prints as.
fn printed(inner: &Value) -> String {
    let item: Item = serde_json::from_value(item("Name", inner)).unwrap();
    item_signature(&no_krate(), &item)
}

fn type_printed(ty: &Value) -> String {
    type_text(&serde_json::from_value(ty.clone()).unwrap())
}

#[test]
fn types_print_the_way_they_are_written() {
    for (ty, expected) in [
        (prim("u32"), "u32"),
        (generic("T"), "T"),
        (named("$crate::fmt::Formatter"), "Formatter"),
        (with_args("std::vec::Vec", angle(&[prim("u8")])), "Vec<u8>"),
        (with_args("Vec", angle(&[])), "Vec"),
        (borrowed(None, false, &generic("T")), "&T"),
        (borrowed(Some("'a"), true, &generic("T")), "&'a mut T"),
        (
            json!({"raw_pointer": {"is_mutable": false, "type": prim("u8")}}),
            "*const u8",
        ),
        (
            json!({"raw_pointer": {"is_mutable": true, "type": prim("u8")}}),
            "*mut u8",
        ),
        (json!({"slice": prim("u8")}), "[u8]"),
        (
            json!({"array": {"type": prim("u8"), "len": "4"}}),
            "[u8; 4]",
        ),
        (json!({"tuple": []}), "()"),
        (json!({"tuple": [prim("u8")]}), "(u8,)"),
        (json!({"tuple": [prim("u8"), prim("i8")]}), "(u8, i8)"),
        (json!("infer"), "_"),
        (
            json!({"impl_trait": [bound("Copy"), {"outlives": "'a"}]}),
            "impl Copy + 'a",
        ),
        (dyn_trait(&["Any"], None), "dyn Any"),
        (
            dyn_trait(&["Any", "Send"], Some("'a")),
            "dyn Any + Send + 'a",
        ),
        (
            json!({"qualified_path": {"name": "Item", "args": null, "self_type": generic("T"), "trait": trait_path("Iterator")}}),
            "<T as Iterator>::Item",
        ),
        (
            json!({"qualified_path": {"name": "Item", "args": null, "self_type": generic("T"), "trait": null}}),
            "T::Item",
        ),
        (
            json!({"qualified_path": {"name": "Item", "args": null, "self_type": generic("T"), "trait": trait_path("")}}),
            "T::Item",
        ),
        (
            with_args(
                "Fn",
                json!({"parenthesized": {"inputs": [prim("u8")], "output": prim("i8")}}),
            ),
            "Fn(u8) -> i8",
        ),
        (
            with_args(
                "Iterator",
                json!({"angle_bracketed": {"args": [], "constraints": [
                    {"name": "Item", "args": null, "binding": {"equality": {"type": prim("u8")}}},
                ]}}),
            ),
            "Iterator<Item = u8>",
        ),
        (
            with_args(
                "Iterator",
                json!({"angle_bracketed": {"args": [], "constraints": [
                    {"name": "Item", "args": null, "binding": {"constraint": [bound("Copy")]}},
                ]}}),
            ),
            "Iterator<Item: Copy>",
        ),
        (
            with_args(
                "Grid",
                json!({"angle_bracketed": {"args": [
                    {"lifetime": "'a"},
                    {"const": {"expr": "_", "value": "4"}},
                    {"const": {"expr": "N", "value": null}},
                    "infer",
                ], "constraints": []}}),
            ),
            "Grid<'a, 4, N, _>",
        ),
        (
            json!({"function_pointer": {
                "sig": {"inputs": [["", prim("u8")], ["named", prim("i8")]], "output": prim("u8"), "is_c_variadic": false},
                "generic_params": [lifetime_param("'a")],
                "header": {"is_const": false, "is_unsafe": true, "is_async": false, "abi": {"C": {"unwind": false}}},
            }}),
            "for<'a> unsafe extern \"C\" fn(u8, named: i8) -> u8",
        ),
    ] {
        assert_eq!(type_printed(&ty), expected);
    }
}

#[test]
fn many_bounds_behind_a_pointer_get_parentheses() {
    assert_eq!(
        type_printed(&borrowed(None, false, &dyn_trait(&["Any", "Send"], None))),
        "&(dyn Any + Send)"
    );
    assert_eq!(
        type_printed(&borrowed(None, false, &dyn_trait(&["Any"], Some("'a")))),
        "&(dyn Any + 'a)"
    );
    assert_eq!(
        type_printed(&borrowed(None, false, &dyn_trait(&["Any"], None))),
        "&dyn Any"
    );
}

fn function(inputs: &[(&str, Value)], output: Option<&Value>) -> Value {
    let mut function = method(true);
    function["function"]["sig"]["inputs"] = inputs
        .iter()
        .map(|(name, ty)| json!([name, ty]))
        .collect::<Vec<_>>()
        .into();
    function["function"]["sig"]["output"] = json!(output);
    function
}

#[test]
fn a_function_prints_its_header_in_rusts_order() {
    let mut full = function(&[], None);
    full["function"]["header"] = json!({"is_const": true, "is_unsafe": true, "is_async": true, "abi": {"C": {"unwind": true}}});
    assert_eq!(
        printed(&full),
        "pub const async unsafe extern \"C\" fn Name()"
    );
    assert_eq!(
        printed(&function(&[("a", prim("u8"))], Some(&prim("i8")))),
        "pub fn Name(a: u8) -> i8"
    );
}

#[test]
fn a_receiver_prints_as_it_is_written() {
    let this = generic("Self");
    for (ty, expected) in [
        (this.clone(), "self"),
        (borrowed(None, false, &this), "&self"),
        (borrowed(None, true, &this), "&mut self"),
        (borrowed(Some("'a"), false, &this), "&'a self"),
        (
            with_args("Box", angle(std::slice::from_ref(&this))),
            "self: Box<Self>",
        ),
    ] {
        assert_eq!(
            printed(&function(&[("self", ty)], None)),
            format!("pub fn Name({expected})")
        );
    }
}

#[test]
fn a_synthetic_parameter_shows_only_in_its_argument() {
    let mut synthetic = function(&[("a", json!({"impl_trait": [bound("Copy")]}))], None);
    synthetic["function"]["generics"]["params"] = json!([
        lifetime_param("'a"),
        type_param("impl Copy", &[bound("Copy")], None, true),
    ]);
    assert_eq!(printed(&synthetic), "pub fn Name<'a>(a: impl Copy)");
}

#[test]
fn a_long_parameter_list_goes_one_to_a_line() {
    let long = "AVeryLongTypeNameThatTakesUpMostOfTheLine";
    assert_eq!(
        printed(&function(
            &[("first", named(long)), ("second", named(long))],
            Some(&prim("u8"))
        )),
        format!("pub fn Name(\n    first: {long},\n    second: {long},\n) -> u8")
    );
}

#[test]
fn generics_print_bounds_defaults_and_where_clauses() {
    let mut generics = function(&[], None);
    generics["function"]["generics"] = json!({
        "params": [
            {"name": "'a", "kind": {"lifetime": {"outlives": ["'b"]}}},
            type_param("T", &[bound("Copy"), bound("Send")], Some(&prim("u8")), false),
            {"name": "N", "kind": {"const": {"type": prim("usize"), "default": "4"}}},
        ],
        "where_predicates": [
            {"bound_predicate": {
                "type": generic("T"),
                "bounds": [{"trait_bound": {"trait": trait_path("Sized"), "generic_params": [], "modifier": "maybe"}}],
                "generic_params": [lifetime_param("'c")],
            }},
            {"lifetime_predicate": {"lifetime": "'a", "outlives": ["'b"]}},
        ],
    });
    assert_eq!(
        printed(&generics),
        "pub fn Name<'a: 'b, T: Copy + Send = u8, const N: usize = 4>()\n\
         where\n    for<'c> T: ?Sized,\n    'a: 'b,"
    );
}

#[test]
fn a_struct_prints_by_its_kind() {
    assert_eq!(printed(&unit_struct()), "pub struct Name;");
    let plain = json!({"plain": {"fields": [1], "has_stripped_fields": false}});
    assert_eq!(
        printed(&json!({"struct": {"kind": plain, "generics": no_generics(), "impls": []}})),
        "pub struct Name"
    );

    let mut private = item("0", &json!({"struct_field": prim("u8")}));
    private["visibility"] = json!("default");
    let krate: Crate = serde_json::from_value(json!({
        "root": 0,
        "index": {"1": item("0", &json!({"struct_field": prim("u8")})), "2": private},
        "paths": {},
    }))
    .unwrap();
    let tuple: Item = serde_json::from_value(item(
        "Name",
        &json!({"struct": {"kind": {"tuple": [1, 2, null]}, "generics": no_generics(), "impls": []}}),
    ))
    .unwrap();
    assert_eq!(
        item_signature(&krate, &tuple),
        "pub struct Name(pub u8, u8, _);"
    );
}

#[test]
fn a_variant_prints_by_its_kind() {
    let field = |name: &str| {
        let mut field = item(name, &json!({"struct_field": prim("u8")}));
        field["visibility"] = json!("default");
        field
    };
    let krate: Crate = serde_json::from_value(json!({
        "root": 0,
        "index": {"1": field("0"), "2": field("a"), "3": field("b")},
        "paths": {},
    }))
    .unwrap();
    for (kind, discriminant, expected) in [
        (json!("plain"), json!(null), "Name"),
        (
            json!("plain"),
            json!({"expr": "4", "value": "4"}),
            "Name = 4",
        ),
        (json!({"tuple": [1]}), json!(null), "Name(u8)"),
        (
            json!({"struct": {"fields": [2, 3], "has_stripped_fields": false}}),
            json!(null),
            "Name { a: u8, b: u8 }",
        ),
    ] {
        let variant: Item = serde_json::from_value(item(
            "Name",
            &json!({"variant": {"kind": kind, "discriminant": discriminant}}),
        ))
        .unwrap();
        assert_eq!(item_signature(&krate, &variant), expected);
    }
}

#[test]
fn a_constant_shows_the_value_rustdoc_has() {
    let constant = |expr: &str, value: Value| json!({"constant": {"type": prim("u8"), "const": {"expr": expr, "value": value}}});
    assert_eq!(
        printed(&constant("4", json!("4"))),
        "pub const Name: u8 = 4;"
    );
    assert_eq!(
        printed(&constant("_", json!("4"))),
        "pub const Name: u8 = 4;"
    );
    assert_eq!(printed(&constant("_", json!(null))), "pub const Name: u8;");
}

#[test]
fn every_other_kind_prints_its_declaration() {
    let copy = bound("Copy");
    let generics = json!({
        "params": [type_param("T", &[], None, false)],
        "where_predicates": [],
    });
    for (inner, expected) in [
        (
            json!({"union": {"generics": generics, "fields": [], "impls": []}}),
            "pub union Name<T>",
        ),
        (
            json!({"enum": {"generics": generics, "variants": [], "impls": []}}),
            "pub enum Name<T>",
        ),
        (
            json!({"trait": {
                "is_auto": true,
                "is_unsafe": true,
                "items": [],
                "generics": generics,
                "bounds": [copy],
                "implementations": [],
            }}),
            "pub unsafe auto trait Name<T>: Copy",
        ),
        (
            json!({"type_alias": {"type": prim("u8"), "generics": generics}}),
            "pub type Name<T> = u8;",
        ),
        (
            json!({"static": {"type": prim("u8"), "is_mutable": true, "is_unsafe": false, "expr": "_"}}),
            "pub static mut Name: u8;",
        ),
        (
            json!({"static": {"type": prim("u8"), "is_mutable": false, "is_unsafe": true, "expr": "4"}}),
            "pub unsafe static Name: u8 = 4;",
        ),
        (
            json!({"macro": "macro_rules! Name { ... }"}),
            "macro_rules! Name { ... }",
        ),
        (json!({"proc_macro": {"kind": "bang"}}), "Name!()"),
        (json!({"proc_macro": {"kind": "attr"}}), "#[Name]"),
        (json!({"proc_macro": {"kind": "derive"}}), "#[derive(Name)]"),
        (json!({"struct_field": prim("u8")}), "pub Name: u8"),
        (
            json!({"assoc_const": {"type": prim("u8"), "value": "4"}}),
            "pub const Name: u8 = 4;",
        ),
        (
            json!({"assoc_const": {"type": prim("u8"), "value": null}}),
            "pub const Name: u8;",
        ),
        (
            json!({"assoc_type": {"generics": no_generics(), "bounds": [copy], "type": prim("u8")}}),
            "type Name: Copy = u8;",
        ),
        (
            json!({"assoc_type": {"generics": no_generics(), "bounds": [], "type": null}}),
            "type Name;",
        ),
        (json!({"module": {"items": []}}), ""),
    ] {
        assert_eq!(printed(&inner), expected);
    }
}

fn an_impl(generics: &Value, for_type: &Value) -> Impl {
    serde_json::from_value(json!({
        "generics": generics,
        "trait": null,
        "for": for_type,
        "items": [],
        "is_negative": false,
        "is_synthetic": false,
        "blanket_impl": null,
    }))
    .unwrap()
}

#[test]
fn an_impl_that_only_repeats_its_type_gets_no_header() {
    let lifetime = json!({"lifetime": "'a"});
    let anonymous = json!({"lifetime": "'_"});
    let args = |args: &[&Value]| json!({"angle_bracketed": {"args": args, "constraints": []}});
    let params = |params: &[Value]| json!({"params": params, "where_predicates": []});
    let t = json!({"type": generic("T")});
    for (generics, for_type) in [
        (no_generics(), named("Foo")),
        (no_generics(), with_args("Foo", args(&[&anonymous]))),
        (
            params(&[lifetime_param("'a")]),
            with_args("Foo", args(&[&lifetime])),
        ),
        (
            params(&[type_param("T", &[], None, false)]),
            with_args("Foo", args(&[&anonymous, &t])),
        ),
    ] {
        assert_eq!(impl_header(&an_impl(&generics, &for_type)), None);
    }
}

#[test]
fn an_impl_that_narrows_its_type_keeps_its_header() {
    let bounded = json!({
        "params": [type_param("T", &[bound("Copy")], None, false)],
        "where_predicates": [],
    });
    for (generics, for_type, expected) in [
        (
            no_generics(),
            with_args("Foo", angle(&[prim("u8")])),
            "impl Foo<u8>",
        ),
        (
            bounded,
            with_args("Foo", angle(&[generic("T")])),
            "impl<T: Copy> Foo<T>",
        ),
        (
            json!({"params": [type_param("T", &[], None, false)], "where_predicates": []}),
            with_args("Foo", angle(&[with_args("Vec", angle(&[generic("T")]))])),
            "impl<T> Foo<Vec<T>>",
        ),
    ] {
        assert_eq!(
            impl_header(&an_impl(&generics, &for_type)).as_deref(),
            Some(expected)
        );
    }
}
