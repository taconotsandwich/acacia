use std::collections::BTreeMap;

use acacia_editor_protocol::{
    EditorHostValue,
    agentic::route_descriptor,
    routes::{RouteArgumentError, RouteType, api, route_spec, route_specs, validate_argument_types},
};
use serde_json::json;

fn value(json: serde_json::Value) -> EditorHostValue {
    EditorHostValue::from_json(json)
}

#[test]
fn every_route_argument_has_a_real_type() {
    crate::initialize_editor_registry();
    for spec in route_specs() {
        for argument in spec.arguments {
            assert_ne!(
                RouteType::parse(argument.ty),
                RouteType::Described,
                "{} argument {} is typed '{}', which says nothing an agent can rely on",
                spec.api,
                argument.name,
                argument.ty
            );
        }
    }
}

/// A result may be described in words only where the registry names a type too
/// large to spell. New words here are a choice, not an accident.
#[test]
fn route_results_are_typed_but_for_the_ones_only_described() {
    crate::initialize_editor_registry();
    let described: Vec<&str> = route_specs()
        .filter(|spec| RouteType::parse(spec.result) == RouteType::Described)
        .map(|spec| spec.result)
        .collect();
    assert_eq!(
        described,
        ["command result; value is the new node asset's project-relative path"]
    );
}

#[test]
fn the_grammar_covers_what_the_registry_writes() {
    crate::initialize_editor_registry();
    let cases = [
        ("string NodeId", json!({"type":"string"})),
        ("u64 EditorJobId", json!({"type":"integer"})),
        ("string NodeId | omitted", json!({"type":"string"})),
        (
            "string (cube | sphere)",
            json!({"type":"string","enum":["cube","sphere"]}),
        ),
        (
            "string: Edit | Playing",
            json!({"type":"string","enum":["Edit","Playing"]}),
        ),
        ("\"2d\" | \"3d\"", json!({"type":"string","enum":["2d","3d"]})),
        (
            "ScanOnly | ImportStale",
            json!({"type":"string","enum":["ScanOnly","ImportStale"]}),
        ),
        ("string|null", json!({"anyOf":[{"type":"string"},{"type":"null"}]})),
        (
            "[f64;2]",
            json!({"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}),
        ),
        (
            "list<number>[4] (RGBA)",
            json!({"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4}),
        ),
        (
            "vec3",
            json!({"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3}),
        ),
        ("list<string NodeId>", json!({"type":"array","items":{"type":"string"}})),
        ("command result", json!({"type":"null"})),
        ("object EditorOperation", json!({"type":"object"})),
        ("Graph snapshot object", json!({"type":"object"})),
        (
            "Graph snapshot object, or null when no Graph is open",
            json!({"anyOf":[{"type":"object"},{"type":"null"}]}),
        ),
        (
            "object { a: string, b?: list<u64> } | null",
            json!({"anyOf":[
                {
                    "type":"object",
                    "properties":{"a":{"type":"string"},"b":{"type":"array","items":{"type":"integer"}}},
                    "required":["a"]
                },
                {"type":"null"}
            ]}),
        ),
    ];
    for (text, schema) in cases {
        assert_eq!(RouteType::parse(text).schema(), schema, "{text}");
    }
}

#[test]
fn a_route_refuses_an_argument_of_the_wrong_type() {
    crate::initialize_editor_registry();
    let spec = route_spec(api::EDITOR_SESSION_WORLD_NODES_SET_ENABLED).unwrap();
    let arguments = |enabled: serde_json::Value| {
        BTreeMap::from([
            ("node".to_string(), value(json!("node-id"))),
            ("enabled".to_string(), value(enabled)),
        ])
    };
    assert!(validate_argument_types(spec, &arguments(json!(true))).is_ok());
    let error = validate_argument_types(spec, &arguments(json!("yes"))).unwrap_err();
    assert!(
        matches!(
            error,
            RouteArgumentError::InvalidArgumentType {
                argument: "enabled",
                expected: "bool",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn optional_arguments_may_be_null_and_required_ones_may_not() {
    crate::initialize_editor_registry();
    let spec = route_spec(api::PROJECT_IMPORT).unwrap();
    let arguments = BTreeMap::from([
        ("paths".to_string(), value(json!(["assets/hero.png"]))),
        ("force".to_string(), EditorHostValue::Null),
    ]);
    assert!(validate_argument_types(spec, &arguments).is_ok());
    let spec = route_spec(api::EDITOR_SESSION_WORLD_NODES_SET_ENABLED).unwrap();
    let arguments = BTreeMap::from([
        ("node".to_string(), EditorHostValue::Null),
        ("enabled".to_string(), value(json!(true))),
    ]);
    assert!(validate_argument_types(spec, &arguments).is_err());
}

#[test]
fn objects_check_what_they_name_and_allow_the_rest() {
    crate::initialize_editor_registry();
    let ty = RouteType::parse("object { name?: string, dimension: \"2d\" | \"3d\" }");
    assert!(ty.accepts(&value(json!({"dimension":"2d"}))));
    assert!(ty.accepts(&value(json!({"dimension":"3d","name":"Hero","extra":1}))));
    assert!(!ty.accepts(&value(json!({"name":"Hero"}))), "required field");
    assert!(!ty.accepts(&value(json!({"dimension":"4d"}))), "unknown value");
    assert!(!ty.accepts(&value(json!({"dimension":"2d","name":7}))));
    assert!(!ty.accepts(&value(json!("2d"))));
    assert!(
        ty.accepts(&value(json!({"dimension":"2d","name":null}))),
        "optional null"
    );
    assert!(!ty.accepts(&value(json!({"dimension":null}))), "required null");
}

#[test]
fn numbers_accept_any_number_and_integers_only_whole_ones() {
    crate::initialize_editor_registry();
    assert!(RouteType::parse("f64").accepts(&value(json!(1))));
    assert!(RouteType::parse("f64").accepts(&value(json!(1.5))));
    assert!(RouteType::parse("u64").accepts(&value(json!(1))));
    assert!(RouteType::parse("u64").accepts(&value(json!(1.0))));
    assert!(!RouteType::parse("u64").accepts(&value(json!(1.5))));
}

#[test]
fn lists_accept_items_of_their_type_and_fixed_lists_only_their_length() {
    crate::initialize_editor_registry();
    let any_length = RouteType::parse("list<string>");
    assert!(any_length.accepts(&value(json!([]))));
    assert!(any_length.accepts(&value(json!(["a", "b", "c"]))));
    assert!(!any_length.accepts(&value(json!(["a", 1]))), "item type");
    assert!(!any_length.accepts(&value(json!("a"))), "not a list");
    let vec3 = RouteType::parse("vec3");
    assert!(vec3.accepts(&value(json!([1, 2.5, 3]))));
    assert!(!vec3.accepts(&value(json!([1, 2]))), "too short");
    assert!(!vec3.accepts(&value(json!([1, 2, 3, 4]))), "too long");
}

#[test]
fn tool_descriptors_carry_real_schemas() {
    crate::initialize_editor_registry();
    let create = route_descriptor(route_spec(api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE).unwrap());
    let options = &create.input_schema["properties"]["options"];
    assert_eq!(options["type"], "object");
    assert_eq!(
        options["properties"]["dimension"]["enum"],
        json!(["general", "2d", "3d"])
    );
    assert_eq!(options["required"], json!(["dimension"]));
    assert!(options["description"].is_string());
    assert_eq!(create.input_schema["required"], json!(["options"]));
    assert_eq!(create.input_schema["additionalProperties"], false);
}
