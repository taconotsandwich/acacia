use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use acacia_editor::project::{
    PlatformBuildError, PlatformBuildParams, PlatformBuildSummary, PlayerBuildOptions,
};
use acacia_editor_protocol::build::{
    BuildConfiguration, BuildOptions, BuildProfile, BuildProfileId, BuildReport, BuildRequest,
    BuildResultKind, BuildSelection, BuildTarget,
};

use super::*;

struct Builder {
    calls: Arc<Mutex<Vec<PlatformBuildParams>>>,
}

impl crate::builds::PlatformBuilder for Builder {
    fn prepare(
        &self,
        project: &str,
        target: &str,
        profile: &str,
        run: bool,
    ) -> Result<PlatformBuildParams, PlatformBuildError> {
        Ok(PlatformBuildParams {
            project_dir: project.into(),
            acacia_bin: "unused-fixture-cli".into(),
            options: PlayerBuildOptions {
                target: Some(target.into()),
                profile: profile.into(),
                ..Default::default()
            },
            run,
        })
    }
    fn run(
        &self,
        params: &PlatformBuildParams,
        _: &BuildCancelHandle,
        output: &mut dyn FnMut(String),
    ) -> Result<PlatformBuildSummary, PlatformBuildError> {
        self.calls.lock().unwrap().push(params.clone());
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(params.project_dir.join("calls.txt"))
            .unwrap();
        writeln!(log, "first:worker").unwrap();
        output("fixture built".into());
        Ok(PlatformBuildSummary {
            label: "fixture build".into(),
        })
    }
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
    let extra = include_str!("../rust_processor_fixture.rs")
        .replace("__CONTROL_PATH__", &format!("{control:?}"));
    writeln!(
        std::fs::OpenOptions::new()
            .append(true)
            .open(&fixture.source)
            .unwrap(),
        "{extra}"
    )
    .unwrap();
    fixture.build();
    let services = fixture.services();
    let calls = Arc::new(Mutex::new(Vec::new()));
    services.background.set_platform_builder(Arc::new(Builder {
        calls: Arc::clone(&calls),
    }));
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
        initial
            .iter()
            .position(|call| call == "first:build.started")
            .unwrap()
            < initial
                .iter()
                .position(|call| call == "first:post.first")
                .unwrap()
    );
    assert_eq!(calls.lock().unwrap().len(), 1);
    std::fs::write(&control, "pre").unwrap();
    let before = fixture.calls().len();
    let refused = build();
    assert_eq!(refused.result, BuildResultKind::Failed);
    assert!(refused.errors[0].contains("fixture refused pre"));
    assert_eq!(
        &fixture.calls()[before..],
        ["first:pre.first", "first:pre.refuse"]
    );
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
            .all(|params| params.options.target.as_deref() == Some("linux")
                && params.options.profile == "dev"
                && !params.run)
    );
    let label = acacia_engine_packages::platform_build_target("linux")
        .unwrap()
        .label;
    let profile = BuildProfile {
        output_path: "artifacts/linux".into(),
        ..BuildProfile::platform(BuildTarget::Linux, BuildConfiguration::Debug, label.into())
    };
    let profile_request = |profile: BuildProfile| BuildRequest {
        selection: BuildSelection::Profile(profile),
        options: BuildOptions::default(),
    };
    let overridden = {
        let _scope = services.extension_scope();
        services.build_pipeline_build(profile_request(profile.clone()))
    };
    let report: BuildReport =
        serde_json::from_value(serde_json::to_value(overridden.value.unwrap()).unwrap()).unwrap();
    assert_eq!(report.result, BuildResultKind::Succeeded);
    assert_eq!(report.output_path, "artifacts/linux");
    assert_eq!(
        calls.lock().unwrap().last().unwrap().options.output_path,
        Some("artifacts/linux".into())
    );
    let renamed = BuildProfile {
        name: "Renamed".into(),
        ..profile
    };
    assert!(
        !services
            .build_pipeline_build(profile_request(renamed))
            .is_success()
    );
    let mut invalid = request();
    invalid.options.wait_for_completion = false;
    assert!(!services.build_pipeline_build(invalid).is_success());
    services.shutdown_with_host();
}
