use super::*;

fn call() -> RouteCallArgs {
    RouteCallArgs {
        route: None,
        args: None,
        batch: None,
        atomic: false,
        expect_revision: None,
    }
}

#[test]
fn a_call_is_read_from_its_flags_and_from_files() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("calls.json");
    std::fs::write(
        &file,
        format!(
            r#"[{{"operation":"{}"}},{{"operation":"{}","args":{{"path":"x"}}}}]"#,
            api::PROJECT_DOCTOR,
            api::PROJECT_CHECK
        ),
    )
    .unwrap();

    let run = RouteCallArgs {
        route: Some(api::PROJECT_CHECK.into()),
        args: Some(r#"{"path":"assets"}"#.into()),
        atomic: true,
        ..call()
    }
    .into_run()
    .unwrap();
    assert_eq!(run.operation.as_deref(), Some(api::PROJECT_CHECK));
    assert_eq!(run.args, Some(json!({"path":"assets"})));
    assert!(run.batch.is_none() && run.atomic && run.expect_revision.is_none());

    let run = RouteCallArgs {
        batch: Some(format!("@{}", file.display())),
        expect_revision: Some(4),
        ..call()
    }
    .into_run()
    .unwrap();
    assert!(run.operation.is_none() && run.args.is_none() && !run.atomic);
    assert_eq!(run.expect_revision, Some(4));
    let calls = run.batch.unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        (calls[0].operation.as_str(), &calls[0].args),
        (api::PROJECT_DOCTOR, &json!({}))
    );
    assert_eq!(calls[1].args, json!({"path":"x"}));
}

#[test]
fn arguments_that_cannot_be_read_say_why() {
    let folder = tempfile::tempdir().unwrap();
    let missing = folder.path().join("missing.json");
    assert!(matches!(
        read_json(&format!("@{}", missing.display())),
        Err(CliError::ArgumentsFile { path, .. }) if path == missing
    ));
    assert!(matches!(read_json("{"), Err(CliError::Json(_))));

    let file = folder.path().join("arguments.json");
    let text = |bytes: usize| format!("7{}", " ".repeat(bytes - 1));
    std::fs::write(&file, text(MAX_MESSAGE_BYTES)).unwrap();
    assert_eq!(read_json(&format!("@{}", file.display())).unwrap(), 7);
    std::fs::write(&file, text(MAX_MESSAGE_BYTES + 1)).unwrap();
    assert!(matches!(
        read_json(&format!("@{}", file.display())),
        Err(CliError::ArgumentsTooLarge)
    ));
}

#[test]
fn a_project_that_is_not_there_is_named() {
    let folder = tempfile::tempdir().unwrap();
    let missing = folder.path().join("missing");
    assert!(matches!(
        enter(&missing),
        Err(CliError::ProjectFolder { path, .. }) if path == missing
    ));
}

#[test]
fn each_event_has_the_cursor_that_goes_on_after_it() {
    let event = |sequence: u64, job: &str| json!({"sequence":sequence,"topic":"job.progress","data":{"jobId":job}});
    let page = json!({"events":[event(4, "s:1"), event(6, "s:2")],"cursor":"s:9"});
    let told = |job| events_of(&page, job).collect::<Vec<_>>();
    let after = |mut event: Value, cursor: &str| {
        event["cursor"] = json!(cursor);
        event
    };
    assert_eq!(
        told(None),
        [after(event(4, "s:1"), "s:4"), after(event(6, "s:2"), "s:6")]
    );
    assert_eq!(told(Some("s:2")), [after(event(6, "s:2"), "s:6")]);
    assert_eq!(events_of(&json!({"events":[],"cursor":null}), None).count(), 0);
}
