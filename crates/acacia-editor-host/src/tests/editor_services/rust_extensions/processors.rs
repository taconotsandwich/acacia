use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use acacia_asset::RuntimeRole;
use acacia_editor_protocol::build::{
    BuildConfiguration, BuildOptions, BuildProfile, BuildProfileId, BuildReport, BuildRequest, BuildResultKind,
    BuildSelection, BuildTarget,
};
use serde_json::Value;

use super::*;
use crate::test_support::route_runner::fixture_runner;

/// A runner that notes each build in `calls` and beside the processors' notes.
fn noting_builds(calls: &Arc<Mutex<Vec<Value>>>) -> Arc<dyn crate::builds::RouteRunner> {
    let calls = Arc::clone(calls);
    fixture_runner(move |worker, _, _, output| {
        calls.lock().unwrap().push(worker.arguments.clone());
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(worker.project_dir.join("calls.txt"))
            .unwrap();
        writeln!(log, "first:worker").unwrap();
        output("fixture built".into());
        Ok(Value::Null)
    })
}

#[test]
fn rust_processors_build_route_and_events_share_the_real_host_pipeline() {
    let fixture = Fixture::new();
    let manifest = fixture.project.path().join("acacia.toml");
    let contents = std::fs::read_to_string(&manifest).unwrap().replace(
        "enabled = []",
        "enabled = [\"acacia-platform-build\", \"acacia-platform-linux\"]",
    );
    std::fs::write(manifest, contents).unwrap();
    let control = fixture.project.path().join("control");
    let extra = include_str!("../rust_processor_fixture.rs").replace("__CONTROL_PATH__", &format!("{control:?}"));
    writeln!(
        std::fs::OpenOptions::new().append(true).open(&fixture.source).unwrap(),
        "{extra}"
    )
    .unwrap();
    fixture.build();
    let services = fixture.services();
    let calls = Arc::new(Mutex::new(Vec::new()));
    services.background.set_route_runner(noting_builds(&calls));
    fixture.install(&services);
    let request = || BuildRequest {
        selection: BuildSelection::Id(BuildProfileId("linux-dev".into())),
        options: BuildOptions::default(),
    };
    let build = || {
        let _scope = services.extension_scope();
        let response = services.build_pipeline_build(request());
        assert!(response.is_success(), "{response:?}");
        serde_json::from_value::<acacia_editor_protocol::build::BuildReport>(
            serde_json::to_value(response.value.unwrap()).unwrap(),
        )
        .unwrap()
    };
    services
        .execute_extension_command("menu:Fixture/Build From Rust")
        .unwrap();
    let initial = fixture.calls();
    assert_eq!(
        initial
            .iter()
            .filter(|call| call.as_str() != "first:build.started")
            .skip(2)
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "first:pre.first",
            "first:pre.refuse",
            "first:pre.last",
            "first:worker",
            "first:post.first",
            "first:post.refuse",
            "first:post.last",
            "first:build.finished",
            "first:build.returned"
        ]
    );
    assert!(
        initial.iter().position(|call| call == "first:build.started").unwrap()
            < initial.iter().position(|call| call == "first:post.first").unwrap()
    );
    assert_eq!(calls.lock().unwrap().len(), 1);
    std::fs::write(&control, "pre").unwrap();
    let before = fixture.calls().len();
    let refused = build();
    assert_eq!(refused.result, BuildResultKind::Failed);
    assert!(refused.errors[0].contains("fixture refused pre"));
    assert_eq!(&fixture.calls()[before..], ["first:pre.first", "first:pre.refuse"]);
    assert_eq!(calls.lock().unwrap().len(), 1);
    std::fs::write(&control, "post").unwrap();
    assert_eq!(build().result, BuildResultKind::Succeeded);
    assert!(fixture.calls().ends_with(&[
        "first:post.first".into(),
        "first:post.refuse".into(),
        "first:post.last".into(),
        "first:build.finished".into()
    ]));
    std::fs::write(&control, "recursive").unwrap();
    assert_eq!(build().result, BuildResultKind::Succeeded);
    assert_eq!(calls.lock().unwrap().len(), 3);
    let before = fixture.calls().len();
    std::fs::write(&control, "assets").unwrap();
    {
        let _scope = services.extension_scope();
        services.postprocess_assets(crate::import_watcher::ImportedAssetChanges {
            events: vec![crate::import_watcher::AssetChangeEvent::imported(
                acacia_core::AssetId::new(),
                "assets/fixture.png",
            )],
        });
        services.deliver_editor_events();
    }
    assert_eq!(
        &fixture.calls()[before..],
        [
            "first:assets.first",
            "first:assets.refuse",
            "first:assets.last",
            "first:assets.changed"
        ]
    );
    let snapshot = services.session().borrow().snapshot();
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("fixture refused post"))
    );
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("fixture refused assets"))
    );
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|arguments| arguments["target"] == "linux"
                && arguments["profile"] == "dev"
                && arguments["options"].is_null())
    );
    let label = acacia_engine_packages::platform_build_target("linux").unwrap().label;
    let profile = BuildProfile {
        output_path: "artifacts/linux".into(),
        ..BuildProfile::platform(
            BuildTarget::Linux,
            BuildConfiguration::Debug,
            RuntimeRole::Client,
            label.into(),
        )
    };
    let profile_request = |profile: BuildProfile| BuildRequest {
        selection: BuildSelection::Profile(profile),
        options: BuildOptions::default(),
    };
    let overridden = {
        let _scope = services.extension_scope();
        services.build_pipeline_build(profile_request(profile.clone()))
    };
    let report: BuildReport = serde_json::from_value(serde_json::to_value(overridden.value.unwrap()).unwrap()).unwrap();
    assert_eq!(report.result, BuildResultKind::Succeeded);
    assert_eq!(report.output_path, "artifacts/linux");
    assert_eq!(calls.lock().unwrap().last().unwrap()["outputPath"], "artifacts/linux");
    let renamed = BuildProfile {
        name: "Renamed".into(),
        ..profile
    };
    assert!(!services.build_pipeline_build(profile_request(renamed)).is_success());
    let mut invalid = request();
    invalid.options.wait_for_completion = false;
    assert!(!services.build_pipeline_build(invalid).is_success());
    services.shutdown_with_host();
}
