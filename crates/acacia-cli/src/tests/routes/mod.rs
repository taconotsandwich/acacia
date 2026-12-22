use acacia_editor_protocol::routes::{Route, route_specs};

use super::*;
use crate::tests::read_back;

mod families;

/// A project whose one node file is not one.
fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'routes'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    std::fs::write(project.path().join("assets/broken.acacia"), "invalid node").unwrap();
    project
}

fn call(api: &str, project: Option<&Path>, arguments: Value) -> Result<RouteReply, CliError> {
    run(api, project, arguments, Arc::default(), None)
}

fn recorded(project: &Path, reply: &RouteReply) -> Job {
    JobStore::read(project, reply.job_id.as_ref().unwrap().as_str()).unwrap()
}

#[test]
fn the_table_serves_each_command_line_route_and_only_project_routes() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    for route in ROUTES {
        let spec = route_spec(route.api).unwrap_or_else(|| panic!("{} has no spec", route.api));
        assert_eq!(spec.scope.as_str(), "project", "{}", route.api);
        assert_eq!(
            ROUTES.iter().filter(|other| other.api == route.api).count(),
            1,
            "{} is served twice",
            route.api
        );
    }
    let behind_feature = |api: &str| match api {
        api::PROJECT_RUN => !cfg!(feature = "run"),
        api::PROJECT_TEST_LIST | api::PROJECT_TEST_RUN => !cfg!(feature = "test"),
        _ => false,
    };
    for spec in route_specs().filter(|spec| matches!(spec.route, Route::Project(_)) && !behind_feature(spec.api)) {
        assert!(
            ROUTES.iter().any(|route| route.api == spec.api),
            "nothing serves {}",
            spec.api
        );
    }
}

#[test]
fn a_route_records_its_job_with_the_report_it_replies_with() {
    let project = project();
    let root = project.path();
    let reply = call(api::PROJECT_CHECK, Some(root), json!({})).unwrap();
    let job = recorded(root, &reply);
    let result = job.result.unwrap();
    let error = reply.error.unwrap();
    assert!(matches!(error, CliError::ValidationIssues { .. }), "{error}");
    assert_eq!(job.status, JobStatus::Failed);
    assert!(!job.cancellation_requested);
    assert_eq!(result["value"], read_back(&reply.value.unwrap()));
    assert_eq!(result["value"]["checked"], 2);
    assert_eq!(result["error"], json!({"code":"failed","message":error.to_string()}));
    assert_eq!(job.label, api::PROJECT_CHECK);
    assert_eq!(job.message, error.to_string());
    assert_eq!(job.progress_percent, 0);
    assert_eq!(job.started_at_ms, Some(job.queued_at_ms));
    assert!(job.duration_ms.is_some_and(|duration| duration > 0.0));

    std::fs::remove_file(root.join("assets/broken.acacia")).unwrap();
    let reply = call(api::PROJECT_CHECK, Some(root), json!({})).unwrap();
    assert!(reply.error.is_none());
    let job = recorded(root, &reply);
    assert_eq!(job.status, JobStatus::Succeeded);
    assert_eq!(job.message, "Completed Acacia.Project.Check.");
    assert_eq!(job.progress_percent, 100);
    assert_eq!(job.result.unwrap(), json!({"value":read_back(&reply.value.unwrap())}));

    let reply = call(api::PROJECT_DOCTOR, Some(root), json!({})).unwrap();
    let job = recorded(root, &reply);
    let ready = reply.error.is_none();
    let value = reply.value.unwrap();
    assert_eq!(value["ready"], ready);
    assert_eq!(value["checks"][0]["name"], "project");
    assert_eq!(job.result.unwrap()["value"], read_back(&value));
    assert_eq!(job.status, if ready { JobStatus::Succeeded } else { JobStatus::Failed });
}

#[test]
fn a_cancelled_route_ends_its_job_cancelled() {
    let project = project();
    for route in ROUTES {
        let arguments = route_spec(route.api)
            .unwrap()
            .arguments
            .iter()
            .filter(|argument| argument.required)
            .map(|argument| {
                let value = if argument.ty.starts_with("list") {
                    json!([])
                } else {
                    json!("x")
                };
                (argument.name.to_owned(), value)
            })
            .collect::<serde_json::Map<_, _>>();
        let reply = run(
            route.api,
            Some(project.path()),
            Value::Object(arguments),
            Arc::new(AtomicBool::new(true)),
            None,
        )
        .unwrap();
        let job = recorded(project.path(), &reply);
        assert_eq!(job.status, JobStatus::Cancelled, "{}", route.api);
        assert!(job.cancellation_requested, "{}", route.api);
        assert_eq!(job.result.unwrap()["error"]["code"], "cancelled", "{}", route.api);
        assert!(reply.value.is_none(), "{}", route.api);
        assert_eq!(reply.error.unwrap().exit_code(), 130, "{}", route.api);
    }
}

#[test]
fn a_process_runs_one_command_after_another_in_the_foreground() {
    let project = project();
    let jobs = [0, 1].map(|_| {
        let reply = run_in_foreground(api::PROJECT_CHECK, Some(project.path()), json!({})).unwrap();
        assert_eq!(reply.value.as_ref().unwrap()["checked"], 2);
        recorded(project.path(), &reply)
    });
    assert_ne!(jobs[0].job_id, jobs[1].job_id);
}

#[test]
fn a_cancelled_check_opens_no_more_node_files() {
    let project = project();
    let call = RouteCall {
        project: Some(project.path()),
        arguments: json!({"path":project.path().join("assets")}),
        cancellation: Arc::new(AtomicBool::new(true)),
    };
    assert!(matches!(check::run(&call), Err(CliError::Cancelled)));
    call.cancellation.store(false, Ordering::Release);
    assert_eq!(check::run(&call).unwrap().value["checked"], 1);
}

#[test]
fn a_result_too_large_for_a_record_is_kept_whole_as_an_artifact() {
    let project = project();
    let label = "x".repeat(DEFAULT_RUN_MAX_BYTES);
    let reply = call(
        api::PROJECT_CHECK,
        Some(project.path()),
        json!({"source":"invalid node","pathLabel":label}),
    )
    .unwrap();
    let result = recorded(project.path(), &reply).result.unwrap();
    assert_eq!(result["truncated"], true);
    assert!(result.to_string().len() <= DEFAULT_RUN_MAX_BYTES);
    let page = JobStore::read_artifact(
        Some(project.path()),
        json!({"artifact":result["artifact"],"maxBytes":1024 * 1024}),
    )
    .unwrap();
    assert_eq!(page["nextOffset"], Value::Null);
    let whole: Value = serde_json::from_str(page["text"].as_str().unwrap()).unwrap();
    assert_eq!(whole["value"], read_back(&reply.value.unwrap()));
}

/// The record an editor made for the work of a worker.
fn editor_job(session: &str, sequence: u64) -> Job {
    Job {
        job_id: JobId::new(session, sequence),
        label: "the editor's run".into(),
        status: JobStatus::Running,
        progress_percent: 20,
        message: "Building".into(),
        cancellation_requested: false,
        result: None,
        queued_at_ms: 5,
        started_at_ms: Some(7),
        duration_ms: None,
    }
}

#[test]
fn a_worker_ends_the_job_the_editor_made_for_it() {
    let project = project();
    let root = project.path();
    let session = new_session_id();
    let store = JobStore::open(root, &session).unwrap();
    let label = "x".repeat(DEFAULT_RUN_MAX_BYTES);
    for (sequence, arguments, cancelled, status) in [
        (1, json!({}), false, JobStatus::Failed),
        (
            2,
            json!({"source":"invalid node","pathLabel":label}),
            false,
            JobStatus::Failed,
        ),
        (3, json!({}), true, JobStatus::Cancelled),
    ] {
        let job = editor_job(&session, sequence);
        store.write(&job).unwrap();
        store.write_artifact(job.job_id.as_str(), 1, "an earlier step").unwrap();
        let reply = run(
            api::PROJECT_CHECK,
            Some(root),
            arguments,
            Arc::new(AtomicBool::new(cancelled)),
            Some(&job.job_id),
        )
        .unwrap();
        assert_eq!(reply.job_id.as_ref(), Some(&job.job_id));
        let ended = recorded(root, &reply);
        assert_eq!(ended.status, status);
        assert_eq!(ended.cancellation_requested, cancelled);
        assert_eq!(ended.message, output::job_message(&reply.error.unwrap().to_string()));
        assert_eq!(
            (ended.label, ended.queued_at_ms, ended.started_at_ms),
            (job.label, job.queued_at_ms, job.started_at_ms)
        );
        assert!(ended.duration_ms.is_some());
        let result = ended.result.unwrap();
        assert_eq!(result["truncated"] == true, sequence == 2, "{result}");
        if sequence == 2 {
            assert_eq!(result["artifact"], format!("{}:2", job.job_id));
        }
    }
    let sessions = std::fs::read_dir(root.join(".acacia/editor/jobs")).unwrap();
    assert_eq!(sessions.count(), 1);
}

#[test]
fn a_worker_whose_job_is_not_running_does_nothing() {
    let project = project();
    let root = project.path();
    let session = new_session_id();
    let store = JobStore::open(root, &session).unwrap();
    let ended = Job {
        status: JobStatus::Cancelled,
        ..editor_job(&session, 1)
    };
    store.write(&ended).unwrap();
    for job in [ended.job_id.clone(), JobId::new(&session, 2)] {
        for project in [Some(root), None] {
            let error = run(
                api::PROJECT_PACKAGES_OVERRIDE_PATH,
                project,
                json!({"create":true}),
                Arc::default(),
                Some(&job),
            )
            .unwrap_err();
            match project {
                Some(_) => assert!(matches!(error, CliError::WorkerJobMissing { job: refused } if refused == job)),
                None => assert!(matches!(error, CliError::ProjectRequired)),
            }
        }
    }
    let kept = std::fs::read_dir(root.join(".acacia")).unwrap();
    assert!(kept.map(|entry| entry.unwrap().file_name()).eq(["editor"]));

    let running = editor_job(&session, 3);
    store.write(&running).unwrap();
    drop(store);
    assert!(matches!(
        run(
            api::PROJECT_CHECK,
            Some(root),
            json!({}),
            Arc::default(),
            Some(&running.job_id)
        ),
        Err(CliError::WorkerJobMissing { .. })
    ));
}

#[test]
fn a_worker_leaves_a_job_the_editor_ended_as_it_is() {
    let project = project();
    let root = project.path();
    let session = new_session_id();
    let store = JobStore::open(root, &session).unwrap();
    let job = editor_job(&session, 1);
    store.write(&job).unwrap();
    let record = JobRecord::of_worker(root, &job.job_id).unwrap();
    let abandoned = Job {
        status: JobStatus::Cancelled,
        message: "The editor stopped waiting.".into(),
        ..job
    };
    store.write(&abandoned).unwrap();
    record.finish(JobStatus::Succeeded, false, "done".into(), json!({"value":1}));
    assert_eq!(JobStore::read(root, abandoned.job_id.as_str()).unwrap(), abandoned);
}

#[test]
fn work_for_a_parent_is_cancelled_when_the_parent_closes_its_pipe() {
    let (reader, mut writer) = io::pipe().unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    cancel_at_end_of(reader, Arc::clone(&cancelled)).unwrap();
    std::io::Write::write_all(&mut writer, b"input ends nothing").unwrap();
    assert!(!cancelled.load(Ordering::Acquire));
    drop(writer);
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while !cancelled.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "the end of the pipe cancelled nothing");
        std::thread::yield_now();
    }
}

#[test]
fn a_call_the_spec_refuses_leaves_no_job() {
    let project = project();
    for arguments in [
        json!({"unknown":true}),
        json!({"path":7}),
        json!(["path"]),
        json!("path"),
    ] {
        assert!(
            call(api::PROJECT_CHECK, Some(project.path()), arguments.clone()).is_err(),
            "{arguments}"
        );
    }
    for api in ["Acacia.Project.Unknown", api::EDITOR_SESSION_SNAPSHOT] {
        let error = call(api, Some(project.path()), json!({})).unwrap_err();
        assert!(
            matches!(&error, CliError::RouteNotServed { api: refused } if refused == api),
            "{error}"
        );
    }
    assert!(!project.path().join(".acacia").exists());
}

#[test]
fn a_folder_that_is_no_project_is_left_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let reply = call(api::PROJECT_CHECK, Some(folder.path()), json!({})).unwrap();
    assert!(reply.job_id.is_none());
    assert_eq!(reply.value.unwrap()["checked"], 1);
    assert!(reply.error.is_some());
    assert!(std::fs::read_dir(folder.path()).unwrap().next().is_none());

    let reply = call(api::PROJECT_DOCTOR, None, json!({})).unwrap();
    assert!(reply.job_id.is_none());
    assert_eq!(reply.value.unwrap()["checks"][0]["name"], "cargo");
}

#[test]
fn a_project_that_cannot_keep_a_record_still_answers() {
    let project = project();
    std::fs::write(project.path().join(".acacia"), "in the way").unwrap();
    let reply = call(api::PROJECT_CHECK, Some(project.path()), json!({})).unwrap();
    assert!(reply.job_id.is_none());
    assert_eq!(reply.value.unwrap()["checked"], 2);
}

#[test]
fn check_takes_a_project_or_one_other_input() {
    let project = project();
    let root = project.path();
    let broken = root.join("assets/broken.acacia");
    for (arguments, label) in [
        (json!({"path":broken}), broken.display().to_string()),
        (json!({"path":root.join("assets")}), broken.display().to_string()),
        (json!({"path":broken,"pathLabel":"staged"}), "staged".into()),
        (json!({"source":"invalid node"}), "-".into()),
        (json!({"source":"invalid node","pathLabel":"staged"}), "staged".into()),
    ] {
        let value = call(api::PROJECT_CHECK, Some(root), arguments.clone())
            .unwrap()
            .value
            .unwrap();
        assert_eq!(value["checked"], 1, "{arguments}");
        assert_eq!(value["errors"].as_array().unwrap().len(), 1, "{arguments}");
        let error = value["errors"][0].as_str().unwrap();
        assert!(error.starts_with(&format!("{label}: ")), "{arguments}: {error}");
    }
    for (project, arguments) in [
        (None, json!({})),
        (Some(root), json!({"path":broken,"source":"invalid node"})),
        (Some(root), json!({"dlc":"dlc.catalog"})),
        (Some(root), json!({"against":"base.catalog"})),
        (
            Some(root),
            json!({"path":broken,"dlc":"dlc.catalog","against":"base.catalog"}),
        ),
    ] {
        let reply = call(api::PROJECT_CHECK, project, arguments.clone()).unwrap();
        assert!(matches!(reply.error, Some(CliError::CheckInput)), "{arguments}");
        assert!(reply.value.is_none(), "{arguments}");
    }
}

#[test]
fn check_compares_a_dlc_catalog_with_its_base() {
    let project = project();
    let reply = call(
        api::PROJECT_CHECK,
        Some(project.path()),
        json!({"dlc":"missing-dlc.catalog","against":"missing-base.catalog"}),
    )
    .unwrap();
    #[cfg(feature = "build")]
    {
        let value = reply.value.unwrap();
        assert_eq!(value["checked"], 1);
        assert_eq!(value["errors"].as_array().unwrap().len(), 1, "{value}");
    }
    #[cfg(not(feature = "build"))]
    assert!(matches!(reply.error, Some(CliError::DlcCheckUnsupported)));
}
