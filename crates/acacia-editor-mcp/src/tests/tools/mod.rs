use super::*;

#[test]
fn typed_requests_reject_ambiguous_batches_and_unknown_arguments() {
    for arguments in [
        json!({}),
        json!({"operation":"x","batch":[]}),
        json!({"batch":[]}),
        json!({"operation":"x","args":[]}),
        json!({"operation":"x","surprise":true}),
    ] {
        assert!(
            build_request("editor.run", &arguments).is_err(),
            "{arguments}"
        );
    }
    let request = build_request(
        "editor.run",
        &json!({"batch":[{"operation":"project.check","args":{"name":"oak"}}]}),
    )
    .unwrap();
    assert_eq!(request.api, "agentic.run");
    assert!(build_request("editor.list", &json!({"schema":"yes"})).is_err());
    assert!(build_request("editor.observe", &json!({"cursor":1})).is_err());
}

#[test]
fn images_are_extracted_from_arbitrary_nested_tool_results() {
    let mut value = json!({"results":[{"value":{"pngBase64":"AAAA","width":2}},{"value":{"preview":{"pngBase64":"BBBB"}}}]});
    let mut content = Vec::new();
    extract_images(&mut value, &mut content);
    assert_eq!(content.len(), 2);
    assert_eq!(value["results"][0]["value"]["imageContentIndex"], 0);
    assert_eq!(
        value["results"][1]["value"]["preview"]["imageContentIndex"],
        1
    );
    assert!(!value.to_string().contains("AAAA"));
}

#[test]
fn atomic_batches_and_expected_revisions_are_advertised_and_accepted() {
    let tools = tool_list();
    let run = tools.iter().find(|tool| tool.name == "editor.run").unwrap();
    let properties = run.input_schema["properties"].as_object().unwrap();
    assert!(properties.contains_key("atomic"));
    assert!(properties.contains_key("expectRevision"));
    let request = build_request(
        "editor.run",
        &json!({"batch":[{"operation":"project.check"}],"atomic":true,"expectRevision":3}),
    )
    .unwrap();
    assert_eq!(request.api, "agentic.run");
    assert!(build_request("editor.run", &json!({"operation":"x","atomic":"yes"})).is_err());
}
