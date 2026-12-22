use super::*;
use crate::session_thread::SessionThread;
use std::time::{Duration, Instant};

/// More than a run's default 64 KiB, with text that takes more than one byte.
#[route("Fixture.Editor.Session.Large", scope = "session")]
fn large() -> String {
    "acacia é ".repeat(20_000)
}

fn start_on(root: &std::path::Path) -> SessionThread {
    let root = root.display().to_string();
    SessionThread::spawn_services(move || {
        let mut state = EditorState::default();
        state.set_project("Artifacts", root, "Loaded");
        state.new_world("assets/worlds/main.acacia");
        Rc::try_unwrap(fixture_with(state)).map_err(|_| "Fixture retained the services".into())
    })
    .unwrap()
}

fn dispatch(owner: &SessionThread, api: &str, arguments: Value) -> EditorHostResponse {
    owner
        .handle()
        .dispatch(acacia_editor_protocol::agentic::request(api, arguments).unwrap())
}

fn run(owner: &SessionThread, arguments: Value) -> Value {
    let submitted = dispatch(owner, "run", arguments);
    assert!(submitted.is_success(), "{submitted:?}");
    let id = serde_json::to_value(submitted.value).unwrap()["jobId"].clone();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let page = dispatch(owner, "observe", json!({"jobId":id}));
        let job = serde_json::to_value(page.value).unwrap()["job"].clone();
        if !matches!(job["status"].as_str(), Some("queued" | "running")) {
            return job;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn read_whole(owner: &SessionThread, artifact: &Value, max_bytes: usize) -> String {
    let mut text = String::new();
    let mut offset = 0;
    loop {
        let answer = dispatch(
            owner,
            "run",
            json!({
                "operation":"Acacia.Project.Jobs.ReadArtifact",
                "args":{"artifact":artifact,"offset":offset,"maxBytes":max_bytes}
            }),
        );
        assert!(answer.is_success(), "{answer:?}");
        let job = serde_json::to_value(answer.value).unwrap();
        assert_eq!(job["status"], "succeeded", "a page is already finished");
        let page = &job["result"]["value"];
        text.push_str(page["text"].as_str().unwrap());
        let Some(next) = page["nextOffset"].as_u64() else {
            assert_eq!(page["totalBytes"], text.len());
            return text;
        };
        offset = next;
    }
}

#[test]
fn a_result_too_large_to_return_reads_back_whole_in_pages() {
    let project = tempfile::tempdir().unwrap();
    let owner = start_on(project.path());
    let job = run(&owner, json!({"operation":"Fixture.Editor.Session.Large"}));
    assert_eq!(job["status"], "succeeded", "{job}");
    let result = &job["result"];
    assert_eq!(result["truncated"], true, "{result}");
    assert!(result.to_string().len() < 64 * 1024);

    // Pages small enough to split the two-byte characters still read back whole.
    let whole: Value = serde_json::from_str(&read_whole(&owner, &result["artifact"], 7001)).unwrap();
    assert_eq!(whole["value"], large());

    // The record of the job holds the same answer, and any later session reads it.
    owner.stop().unwrap();
    let later = start_on(project.path());
    let read = dispatch(&later, "observe", json!({"jobId":job["jobId"]}));
    let read = serde_json::to_value(read.value).unwrap()["job"].clone();
    assert_eq!(read["result"]["artifact"], result["artifact"]);
    let whole: Value = serde_json::from_str(&read_whole(&later, &result["artifact"], 65_536)).unwrap();
    assert_eq!(whole["value"], large());
    later.stop().unwrap();
}

#[test]
fn a_batch_too_large_to_return_keeps_each_step_and_the_whole() {
    let project = tempfile::tempdir().unwrap();
    let owner = start_on(project.path());
    let job = run(
        &owner,
        // Truncated steps are small, so it takes many to overflow the smallest budget.
        json!({"batch":vec![json!({"operation":"Fixture.Editor.Session.Large"}); 12],"maxBytes":1024}),
    );
    assert_eq!(job["status"], "succeeded", "{job}");
    let whole = read_whole(&owner, &job["result"]["artifact"], 65_536);
    let whole: Value = serde_json::from_str(&whole).unwrap();
    let step = &whole["results"][0];
    assert_eq!(step["truncated"], true, "{step}");
    let step: Value = serde_json::from_str(&read_whole(&owner, &step["artifact"], 65_536)).unwrap();
    assert_eq!(step["value"], large());
    owner.stop().unwrap();
}

#[test]
fn artifacts_refuse_bad_requests_and_paths_outside_the_store() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("secret.artifact"), "kept out").unwrap();
    let owner = start_on(project.path());
    for artifact in ["../../../../secret", "not-a-session:1:1", "1:1"] {
        let answer = dispatch(
            &owner,
            "run",
            json!({"operation":"Acacia.Project.Jobs.ReadArtifact","args":{"artifact":artifact}}),
        );
        assert!(!answer.is_success(), "{artifact}");
    }
    let job = run(&owner, json!({"operation":"Fixture.Editor.Session.Large"}));
    let artifact = &job["result"]["artifact"];
    for args in [
        json!({"artifact":artifact,"maxBytes":0}),
        json!({"artifact":artifact,"maxBytes":2_000_000}),
        json!({"artifact":artifact,"offset":100_000_000}),
        // Inside the first two-byte character, after `{"value":"acacia `.
        json!({"artifact":artifact,"offset":18}),
    ] {
        let answer = dispatch(
            &owner,
            "run",
            json!({"operation":"Acacia.Project.Jobs.ReadArtifact","args":args}),
        );
        assert!(!answer.is_success(), "{args}");
    }
    owner.stop().unwrap();
}

#[test]
fn without_a_project_a_large_result_is_only_truncated() {
    let services = fixture();
    let submitted = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Large"}));
    let job = finish(&services, serde_json::to_value(submitted.value).unwrap());
    assert_eq!(job["result"]["truncated"], true);
    assert!(job["result"].get("artifact").is_none(), "{job}");
    services.shutdown_with_host();
}

#[route("Fixture.Editor.Session.LargeImage", scope = "session")]
fn large_image() -> Value {
    json!({"pngBase64": "A".repeat(6 * 1024 * 1024)})
}

#[test]
fn retained_outcome_reserve_truncates_images_when_prior_jobs_fill_the_budget() {
    let services = fixture();
    for index in 0..4 {
        let submitted = invoke(
            &services,
            "run",
            json!({"operation":"Fixture.Editor.Session.LargeImage"}),
        );
        assert!(submitted.is_success(), "{submitted:?}");
        let job = finish(&services, serde_json::to_value(submitted.value).unwrap());
        assert_eq!(job["status"], "succeeded", "job {index}: {job}");
        assert_eq!(
            job["result"]["images"].as_array().map(Vec::len),
            Some(1),
            "job {index} must retain its image while room remains"
        );
        assert!(job["result"]["value"].get("imageTruncated").is_none());
    }

    let submitted = invoke(
        &services,
        "run",
        json!({"operation":"Fixture.Editor.Session.LargeImage"}),
    );
    assert!(submitted.is_success(), "{submitted:?}");
    let job = finish(&services, serde_json::to_value(submitted.value).unwrap());
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(
        job["result"]["value"]["imageTruncated"], true,
        "the reserve must bound retained images before MAX_RETAINED_BYTES is reached"
    );
    assert!(job["result"].get("images").is_none());
    services.shutdown_with_host();
}
