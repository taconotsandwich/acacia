use super::*;
use acacia_binary::{Table, Value};

#[test]
fn hook_requests_carry_the_component_values_as_json() {
    let values = Table::from([
        (
            "Offset".to_owned(),
            Value::Array(vec![Value::Float(1.5), Value::Float(-2.0)]),
        ),
        ("Label".to_owned(), Value::String("turret".into())),
    ]);
    let target = ComponentEditorTarget {
        component_type: "script://GameAssembly/Game.Turret",
        values: &values,
    };
    let request: serde_json::Value = serde_json::from_str(
        &request_json(ComponentEditorHook::Validate { changed: "Offset" }, &target).unwrap(),
    )
    .unwrap();
    assert_eq!(
        request,
        serde_json::json!({
            "hook": "validate",
            "componentType": "script://GameAssembly/Game.Turret",
            "changed": "Offset",
            "values": { "Offset": [1.5, -2.0], "Label": "turret" },
        })
    );
    let added: serde_json::Value =
        serde_json::from_str(&request_json(ComponentEditorHook::Added, &target).unwrap()).unwrap();
    assert_eq!(added["hook"], "added");
    assert!(added["changed"].is_null());
}

#[test]
fn replies_become_edits_and_an_optional_refusal() {
    assert_eq!(
        parse_reply(
            r#"{"edits":[{"path":"Damping","value":"100"}],"refusal":{"message":"Capped.","fixed":true}}"#
        ),
        Ok(ComponentEditorOutcome {
            edits: vec![ComponentFieldEdit {
                path: "Damping".into(),
                value: "100".into(),
            }],
            refusal: Some(ComponentEditorRefusal {
                message: "Capped.".into(),
                fixed: true,
            }),
        })
    );
    assert_eq!(
        parse_reply(r#"{"edits":[],"refusal":null}"#),
        Ok(ComponentEditorOutcome::default())
    );
    assert_eq!(
        parse_reply(r#"{"edits":[{"path":"Damping"}],"refusal":null}"#),
        Err("The component editor reply is invalid: 'value' is not a string.".into())
    );
    assert!(parse_reply("{}").is_err());
}
