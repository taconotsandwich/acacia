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
        assert!(ToolCall::parse("run", arguments.clone()).is_err(), "{arguments}");
    }
    let call = ToolCall::parse(
        "run",
        json!({"batch":[{"operation":"project.check","args":{"name":"oak"}}]}),
    );
    let Ok(ToolCall::Run(run)) = call else {
        panic!("{call:?}");
    };
    assert_eq!(run.batch.unwrap()[0].operation, "project.check");
    assert!(ToolCall::parse("list", json!({"schema":"yes"})).is_err());
    assert!(ToolCall::parse("observe", json!({"cursor":1})).is_err());
}

#[test]
fn images_are_extracted_from_arbitrary_nested_tool_results() {
    let mut value =
        json!({"results":[{"value":{"pngBase64":"AAAA","width":2}},{"value":{"preview":{"pngBase64":"BBBB"}}}]});
    let mut content = Vec::new();
    extract_images(&mut value, &mut content);
    assert_eq!(content.len(), 2);
    assert_eq!(value["results"][0]["value"]["imageContentIndex"], 0);
    assert_eq!(value["results"][1]["value"]["preview"]["imageContentIndex"], 1);
    assert!(!value.to_string().contains("AAAA"));
}

#[test]
fn atomic_batches_and_expected_revisions_are_advertised_and_accepted() {
    let tools = tool_list();
    let run = tools.iter().find(|tool| tool.name == "run").unwrap();
    let properties = run.input_schema["properties"].as_object().unwrap();
    assert!(properties.contains_key("atomic"));
    assert!(properties.contains_key("expectRevision"));
    let call = ToolCall::parse(
        "run",
        json!({"batch":[{"operation":"project.check"}],"atomic":true,"expectRevision":3}),
    );
    let Ok(ToolCall::Run(run)) = call else {
        panic!("{call:?}");
    };
    assert_eq!((run.atomic, run.expect_revision), (true, Some(3)));
    assert!(ToolCall::parse("run", json!({"operation":"x","atomic":"yes"})).is_err());
}
