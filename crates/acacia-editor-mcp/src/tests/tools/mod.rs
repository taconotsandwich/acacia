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
    assert!(build_request(
        "editor.dispatch",
        &json!({ "api": "X.Route", "command": true })
    )
    .is_err());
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
    let tools = tool_list();
    let count = tools.as_array().unwrap().len();
    assert_eq!(count, 7);
    assert!(count < 10);
    assert!(tools[0]["inputSchema"]["properties"]
        .get("command")
        .is_none());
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
