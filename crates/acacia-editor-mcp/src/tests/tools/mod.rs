use super::*;

#[test]
fn dispatch_forwards_only_api_and_arguments() {
    let request = build_request(
        "editor.dispatch",
        &json!({ "api": "X.Route", "arguments": { "name": "n" } }),
    )
    .unwrap();
    assert_eq!(
        request_json(&request),
        json!({ "api": "X.Route", "arguments": { "name": "n" } })
    );
    assert!(
        build_request(
            "editor.dispatch",
            &json!({ "api": "X.Route", "command": true })
        )
        .is_err()
    );
}

#[test]
fn describe_lists_all_without_api_and_one_with() {
    let all = build_request("editor.describe", &json!({})).unwrap();
    assert_eq!(all.api, api::HEADLESS_DESCRIBE_ROUTES);
    assert!(all.arguments.is_empty());
    let one = build_request("editor.describe", &json!({ "api": "Some.Route" })).unwrap();
    let one = request_json(&one);
    assert_eq!(one["api"], api::HEADLESS_DESCRIBE_ROUTE);
    assert_eq!(one["arguments"]["api"], "Some.Route");
    assert!(one["arguments"].get("route").is_none());
}

#[test]
fn tool_arguments_reject_a_non_string_route_description() {
    for api in [Value::Null, json!(42), json!([]), json!({})] {
        let error = build_request("editor.describe", &json!({ "api": api })).unwrap_err();
        assert!(error.contains("string 'api'"), "{error}");
    }
}

#[test]
fn tool_arguments_reject_fields_the_schema_forbids() {
    for (tool, arguments, field) in [
        (
            "editor.select",
            json!({ "node": "n1", "nodes": ["n2"] }),
            "nodes",
        ),
        (
            "editor.set_property",
            json!({ "node": "n1", "componentType": "C", "path": "field", "value": 3, "undo": false }),
            "undo",
        ),
    ] {
        let error = build_request(tool, &arguments).unwrap_err();
        assert!(
            error.contains(&format!("does not accept a '{field}'")),
            "{error}"
        );
    }
}

#[test]
fn sugar_tools_map_to_their_routes() {
    let select = build_request("editor.select", &json!({ "node": "n1" })).unwrap();
    let select = request_json(&select);
    assert_eq!(select["api"], api::WORLD_SELECTION_SET);
    assert_eq!(select["arguments"]["node"], "n1");

    let viewport_render = build_request(
        "editor.viewport.render_frame",
        &json!({ "width": 320, "height": 180 }),
    )
    .unwrap();
    let viewport_render = request_json(&viewport_render);
    assert_eq!(viewport_render["api"], api::VIEWPORT_RENDER_FRAME);
    assert_eq!(viewport_render["arguments"]["width"], 320);
    assert_eq!(viewport_render["arguments"]["height"], 180);

    let game_view_render = build_request("editor.game_view.render_frame", &json!({})).unwrap();
    let game_view_render = request_json(&game_view_render);
    assert_eq!(game_view_render["api"], api::GAME_VIEW_RENDER_FRAME);
    assert_eq!(game_view_render["arguments"], json!({}));

    let play = build_request("editor.game_view.play", &json!({ "action": "step" })).unwrap();
    let play = request_json(&play);
    assert_eq!(play["api"], api::GAME_VIEW_PLAY);
    assert_eq!(play["arguments"]["action"], "step");

    assert!(build_request("editor.render_frame", &json!({})).is_err());
    assert!(build_request("editor.play", &json!({})).is_err());
}

#[test]
fn render_sugar_enforces_the_registry_dimension_contract() {
    for tool in [
        "editor.viewport.render_frame",
        "editor.game_view.render_frame",
    ] {
        assert!(build_request(tool, &json!({})).is_ok());
        assert!(build_request(tool, &json!({ "width": 1, "height": 4096 })).is_ok());

        for partial in [json!({ "width": 320 }), json!({ "height": 180 })] {
            let error = build_request(tool, &partial).unwrap_err();
            assert!(error.contains("'width' and 'height' together"));
        }
        for outside_range in [
            json!({ "width": 0, "height": 1 }),
            json!({ "width": 1, "height": 4097 }),
        ] {
            let error = build_request(tool, &outside_range).unwrap_err();
            assert!(error.contains("1..=4096"));
        }
    }
}

#[test]
fn set_property_requires_all_fields() {
    assert!(build_request("editor.set_property", &json!({ "node": "n1" })).is_err());
    let ok = build_request(
        "editor.set_property",
        &json!({ "node": "n1", "componentType": "C", "path": "field", "value": 3 }),
    )
    .unwrap();
    let ok = request_json(&ok);
    assert_eq!(ok["api"], api::INSPECTION_INSPECTOR_SET_VALUE);
    assert_eq!(ok["arguments"]["node"], "n1");
    assert_eq!(ok["arguments"]["value"], 3);
    assert_eq!(ok.as_object().unwrap().len(), 2);
}

#[test]
fn unknown_tool_is_an_error() {
    assert!(build_request("editor.nope", &json!({})).is_err());
}

#[test]
fn tool_list_exposes_seven_tools_under_the_cap() {
    let tools = serde_json::to_value(tool_list()).unwrap();
    let count = tools.as_array().unwrap().len();
    assert_eq!(count, 7);
    assert!(count < 10);
    assert!(
        tools[0]["inputSchema"]["properties"]
            .get("command")
            .is_none()
    );
    for index in [2, 3] {
        assert_eq!(
            tools[index]["inputSchema"]["properties"]["width"]["minimum"],
            1
        );
        assert_eq!(
            tools[index]["inputSchema"]["properties"]["width"]["maximum"],
            4096
        );
        assert_eq!(
            tools[index]["inputSchema"]["dependentRequired"]["width"],
            json!(["height"])
        );
    }
    assert_eq!(
        tools[4]["inputSchema"]["properties"]["action"]["enum"],
        json!(["enter", "stop", "pause", "resume", "step", "state"])
    );
}

#[test]
fn strip_png_payload_replaces_only_the_base64_field() {
    let stripped = strip_png_payload(json!({
        "width": 4, "nonBlank": true, "pngBase64": "AAAA"
    }));
    assert_eq!(stripped["width"], 4);
    assert_eq!(stripped["nonBlank"], true);
    assert_eq!(stripped["pngBase64"], "<returned as image content>");
}

fn request_json(request: &EditorHostRequest) -> Value {
    serde_json::to_value(request).unwrap()
}

#[test]
fn generated_schemas_match_the_hand_written_literals() {
    let tools = serde_json::to_value(tool_list()).unwrap();
    let mut expected = hand_written_schemas();

    // The generated schemas repeat the literals except in the places below,
    // where the literal had drifted from the registry it describes.
    //
    // 1. Argument descriptions are now the route's own wording.
    describe(
        &mut expected[2],
        "width",
        "Capture width in pixels (1..=4096); must be supplied with height.",
    );
    describe(
        &mut expected[2],
        "height",
        "Capture height in pixels (1..=4096); must be supplied with width.",
    );
    describe(
        &mut expected[3],
        "width",
        "Capture width in pixels (1..=4096); must be supplied with height.",
    );
    describe(
        &mut expected[3],
        "height",
        "Capture height in pixels (1..=4096); must be supplied with width.",
    );
    describe(
        &mut expected[4],
        "action",
        "Play lifecycle action; omitted means state.",
    );
    describe(&mut expected[5], "node", "Node to select.");
    describe(&mut expected[6], "node", "Node id.");
    describe(
        &mut expected[6],
        "componentType",
        "Component descriptor key/name/id/display name.",
    );
    describe(&mut expected[6], "path", "Property path.");
    describe(&mut expected[6], "value", "New property value.");

    // 2. Both sugar tools forward a fixed argument set, so an unknown key is now
    //    rejected by the schema instead of being accepted and dropped.
    expected[5]["additionalProperties"] = json!(false);
    expected[6]["additionalProperties"] = json!(false);

    for (index, schema) in expected.iter().enumerate() {
        assert_eq!(
            &tools[index]["inputSchema"], schema,
            "inputSchema for {}",
            tools[index]["name"]
        );
    }
}

#[test]
fn route_backed_schemas_track_the_registry() {
    let tools = serde_json::to_value(tool_list()).unwrap();
    for (index, api, exposed) in [
        (2, api::VIEWPORT_RENDER_FRAME, RENDER_FRAME_ARGUMENTS),
        (3, api::GAME_VIEW_RENDER_FRAME, RENDER_FRAME_ARGUMENTS),
        (4, api::GAME_VIEW_PLAY, PLAY_ARGUMENTS),
        (5, api::WORLD_SELECTION_SET, SELECT_ARGUMENTS),
        (
            6,
            api::INSPECTION_INSPECTOR_SET_VALUE,
            SET_PROPERTY_ARGUMENTS,
        ),
    ] {
        let schema = &tools[index]["inputSchema"];
        let spec = route_spec(api).unwrap_or_else(|| panic!("{api} is not registered"));
        let properties = schema["properties"]
            .as_object()
            .unwrap_or_else(|| panic!("{api} generated no properties"));

        let mut generated: Vec<&str> = properties.keys().map(String::as_str).collect();
        let mut exposed_names: Vec<&str> = exposed.iter().map(|argument| argument.name).collect();
        generated.sort_unstable();
        exposed_names.sort_unstable();
        assert_eq!(generated, exposed_names, "{api} property names");

        for argument in spec.arguments {
            if !properties.contains_key(argument.name) {
                continue;
            }
            assert_eq!(
                properties[argument.name]["description"],
                json!(argument.description),
                "{api} '{}' description",
                argument.name
            );
        }

        let required: Vec<&str> = schema["required"]
            .as_array()
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let expected_required: Vec<&str> = spec
            .arguments
            .iter()
            .filter(|argument| {
                exposed
                    .iter()
                    .any(|item| item.name == argument.name && (argument.required || item.required))
            })
            .map(|argument| argument.name)
            .collect();
        assert_eq!(required, expected_required, "{api} required arguments");
        assert_eq!(schema["additionalProperties"], json!(false), "{api}");
    }
}

#[test]
fn registry_types_map_deliberately_to_json_schema() {
    for (ty, expected) in [
        ("string", Some("string")),
        ("string NodeId", Some("string")),
        ("string: begin | update | end", Some("string")),
        ("string (cube | sphere | plane | capsule)", Some("string")),
        ("bool", Some("boolean")),
        ("u32", Some("integer")),
        ("u64", Some("integer")),
        ("i32", Some("integer")),
        ("f64", Some("number")),
        ("number", Some("number")),
        ("list<string NodeId>", Some("array")),
        ("list<number>[4] (RGBA)", Some("array")),
        ("[f64;2]", Some("array")),
        ("object { mode: ScanOnly | ImportStale }", Some("object")),
        // Alternatives and unknown spellings stay untyped instead of guessing.
        ("string | list<string>", None),
        ("string|null", None),
        (
            "string | object { stableId?: string, displayName?: string }",
            None,
        ),
        ("string | bool | number | object PropertyValue", None),
        ("string NodeId | omitted", None),
        ("EditorTransform3D", None),
    ] {
        assert_eq!(schema_type(ty), expected, "type '{ty}'");
    }

    assert_eq!(
        enum_values("string: enter | stop | state"),
        Some(vec![json!("enter"), json!("stop"), json!("state")])
    );
    assert_eq!(
        enum_values("string (cube | sphere)"),
        Some(vec![json!("cube"), json!("sphere")])
    );
    assert_eq!(enum_values("string"), None);
    assert_eq!(enum_values("list<number>[4] (RGBA)"), None);
    assert_eq!(enum_values("object { mode: ScanOnly | ImportStale }"), None);
}

fn describe(schema: &mut Value, property: &str, description: &str) {
    schema["properties"][property]["description"] = json!(description);
}

/// The seven `inputSchema` literals `tool_list` carried before they were
/// generated from the route registry, in tool order.
fn hand_written_schemas() -> Vec<Value> {
    vec![
        json!({
            "type": "object",
            "properties": {
                "api": { "type": "string", "description": "Canonical route name returned by editor.describe." },
                "arguments": { "type": "object", "description": "Route arguments (ordinary JSON)." }
            },
            "required": ["api"],
            "additionalProperties": false
        }),
        json!({
            "type": "object",
            "properties": {
                "api": { "type": "string", "description": "Route to describe; omit to list all routes." }
            }
        }),
        json!({
            "type": "object",
            "properties": {
                "width": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture width in pixels; provide together with height." },
                "height": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture height in pixels; provide together with width." }
            },
            "dependentRequired": { "width": ["height"], "height": ["width"] },
            "additionalProperties": false
        }),
        json!({
            "type": "object",
            "properties": {
                "width": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture width in pixels; provide together with height." },
                "height": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture height in pixels; provide together with width." }
            },
            "dependentRequired": { "width": ["height"], "height": ["width"] },
            "additionalProperties": false
        }),
        json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["enter", "stop", "pause", "resume", "step", "state"], "description": "Play action (default: state)." }
            },
            "additionalProperties": false
        }),
        json!({
            "type": "object",
            "properties": {
                "node": { "type": "string", "description": "World node id to select." }
            },
            "required": ["node"]
        }),
        json!({
            "type": "object",
            "properties": {
                "node": { "type": "string", "description": "World node id." },
                "componentType": { "type": "string", "description": "Component type / stable id." },
                "path": { "description": "Field path (string field name or structured path)." },
                "value": { "description": "New value (string, number, bool, or object)." }
            },
            "required": ["node", "componentType", "path", "value"]
        }),
    ]
}
