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
fn package_editor_processors_build_route_and_events_share_the_real_host_pipeline() {
    let fixture = Fixture::new(&["processors"]);
    let manifest = acacia_project::manifest::find_project_manifest(fixture.project.path()).unwrap();
    let contents = std::fs::read_to_string(&manifest).unwrap().replace(
        "enabled = []",
        "enabled = [\"acacia-platform-build\", \"acacia-platform-linux\"]",
    );
    std::fs::write(manifest, contents).unwrap();
    let control = fixture.project.path().join("control");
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

#[test]
fn build_and_asset_processors_interleave_by_execution_order_across_csharp_and_linked_rust() {
    use crate::managed_editor::tests::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir};
    use crate::test_support::managed_editor::build_fixture_assembly;

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let _ = crate::managed_editor::shutdown_startup_session();

    let fixture = Fixture::new(&["processors"]);
    let manifest = acacia_project::manifest::find_project_manifest(fixture.project.path()).unwrap();
    let contents = std::fs::read_to_string(&manifest).unwrap().replace(
        "enabled = []",
        "enabled = [\"acacia-platform-build\", \"acacia-platform-linux\"]",
    );
    std::fs::write(manifest, contents).unwrap();
    let control = fixture.project.path().join("control");

    let log_json = serde_json::to_string(fixture.log.to_str().unwrap()).unwrap();
    let control_json = serde_json::to_string(control.to_str().unwrap()).unwrap();
    let csharp_source = format!(
        r#"
using System;
using System.IO;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Engine;

public static class InterleavedLog
{{
    public static void Write(string line) => File.AppendAllText({log_json}, line + "\n");

    public static string Control() => File.Exists({control_json}) ? File.ReadAllText({control_json}).Trim() : "";
}}

[ExecutionOrder(-15)]
public sealed class CsEarlyBuild : BuildProcessor
{{
    public override void OnPreprocessBuild(BuildProfile profile)
    {{
        InterleavedLog.Write("cs:pre.early");
        if (InterleavedLog.Control() == "cs-pre")
            throw new InvalidOperationException("cs refused pre");
    }}

    public override void OnPostprocessBuild(BuildReport report)
    {{
        InterleavedLog.Write("cs:post.early");
        if (InterleavedLog.Control() == "post")
            throw new InvalidOperationException("cs refused post");
    }}
}}

[ExecutionOrder(0)]
public sealed class CsMiddleBuild : BuildProcessor
{{
    public override void OnPreprocessBuild(BuildProfile profile) => InterleavedLog.Write("cs:pre.middle");

    public override void OnPostprocessBuild(BuildReport report) => InterleavedLog.Write("cs:post.middle");
}}

[ExecutionOrder(20)]
public sealed class CsLateBuild : BuildProcessor
{{
    public override void OnPreprocessBuild(BuildProfile profile) => InterleavedLog.Write("cs:pre.late");

    public override void OnPostprocessBuild(BuildReport report) => InterleavedLog.Write("cs:post.late");
}}

[ExecutionOrder(-15)]
public sealed class CsEarlyAssets : AssetPostprocessor
{{
    public override void OnPostprocessAllAssets(AssetChanges changes)
    {{
        InterleavedLog.Write("cs:assets.early");
        if (InterleavedLog.Control() == "assets")
            throw new InvalidOperationException("cs refused assets");
    }}
}}

[ExecutionOrder(0)]
public sealed class CsMiddleAssets : AssetPostprocessor
{{
    public override void OnPostprocessAllAssets(AssetChanges changes) => InterleavedLog.Write("cs:assets.middle");
}}

[ExecutionOrder(20)]
public sealed class CsLateAssets : AssetPostprocessor
{{
    public override void OnPostprocessAllAssets(AssetChanges changes) => InterleavedLog.Write("cs:assets.late");
}}
"#
    );

    let build_dir = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&dotnet, build_dir.path(), &csharp_source);
    let services = fixture.services();
    let calls = Arc::new(Mutex::new(Vec::new()));
    services.background.set_route_runner(noting_builds(&calls));
    let linked = fixture.linked(&services);
    services
        .reload_extensions_with(
            Some(&assembly),
            &crate::managed_editor::CoreClrDeclarationProducer,
            &|| Ok(linked.clone()),
        )
        .unwrap();

    let build = || {
        let _scope = services.extension_scope();
        let response = services.build_pipeline_build(BuildRequest {
            selection: BuildSelection::Id(BuildProfileId("linux-dev".into())),
            options: BuildOptions::default(),
        });
        assert!(response.is_success(), "{response:?}");
        serde_json::from_value::<BuildReport>(serde_json::to_value(response.value.unwrap()).unwrap()).unwrap()
    };

    // 1. Happy path: preprocess and postprocess strictly interleave by ExecutionOrder across C# and Rust.
    let before = fixture.calls().len();
    assert_eq!(build().result, BuildResultKind::Succeeded);
    let ran: Vec<String> = fixture.calls()[before..]
        .iter()
        .filter(|line| line.as_str() != "first:build.started" && line.as_str() != "first:build.finished")
        .cloned()
        .collect();
    assert_eq!(
        ran,
        [
            "first:pre.first",
            "cs:pre.early",
            "first:pre.refuse",
            "cs:pre.middle",
            "first:pre.last",
            "cs:pre.late",
            "first:worker",
            "first:post.first",
            "cs:post.early",
            "first:post.refuse",
            "cs:post.middle",
            "first:post.last",
            "cs:post.late",
        ],
        "build processors must interleave by ExecutionOrder across C# and linked Rust"
    );

    // 2. Preprocess fail-fast when C# (-15) throws: stops both C# and Rust processors after -15.
    std::fs::write(&control, "cs-pre").unwrap();
    let before = fixture.calls().len();
    let refused_cs = build();
    assert_eq!(refused_cs.result, BuildResultKind::Failed);
    assert!(refused_cs.errors[0].contains("cs refused pre"), "{refused_cs:?}");
    assert_eq!(
        &fixture.calls()[before..],
        ["first:pre.first", "cs:pre.early"],
        "C# preprocess failure must stop later Rust and C# preprocessors"
    );

    // 3. Preprocess fail-fast when Rust (-10) fails: stops later C# and Rust processors after -10.
    std::fs::write(&control, "pre").unwrap();
    let before = fixture.calls().len();
    let refused_rust = build();
    assert_eq!(refused_rust.result, BuildResultKind::Failed);
    assert!(
        refused_rust.errors[0].contains("fixture refused pre"),
        "{refused_rust:?}"
    );
    assert_eq!(
        &fixture.calls()[before..],
        ["first:pre.first", "cs:pre.early", "first:pre.refuse"],
        "Rust preprocess failure must stop later C# and Rust preprocessors"
    );

    // 4. Postprocess continues and collects failures from both providers in ExecutionOrder.
    std::fs::write(&control, "post").unwrap();
    let before = fixture.calls().len();
    assert_eq!(build().result, BuildResultKind::Succeeded);
    let post_ran: Vec<String> = fixture.calls()[before..]
        .iter()
        .filter(|line| line.as_str() != "first:build.started" && line.as_str() != "first:build.finished")
        .cloned()
        .collect();
    assert_eq!(
        post_ran,
        [
            "first:pre.first",
            "cs:pre.early",
            "first:pre.refuse",
            "cs:pre.middle",
            "first:pre.last",
            "cs:pre.late",
            "first:worker",
            "first:post.first",
            "cs:post.early",
            "first:post.refuse",
            "cs:post.middle",
            "first:post.last",
            "cs:post.late",
        ]
    );
    let console = services.session().borrow().snapshot().console_entries;
    assert!(console.iter().any(|entry| entry.message.contains("cs refused post")));
    assert!(
        console
            .iter()
            .any(|entry| entry.message.contains("fixture refused post"))
    );

    // 5. Asset postprocessors interleave by ExecutionOrder and collect failures from both providers.
    std::fs::write(&control, "assets").unwrap();
    let before = fixture.calls().len();
    {
        let _scope = services.extension_scope();
        services.postprocess_assets(crate::import_watcher::ImportedAssetChanges {
            events: vec![crate::import_watcher::AssetChangeEvent::imported(
                acacia_core::AssetId::new(),
                "assets/interleaved.png",
            )],
        });
        services.deliver_editor_events();
    }
    assert_eq!(
        &fixture.calls()[before..],
        [
            "first:assets.first",
            "cs:assets.early",
            "first:assets.refuse",
            "cs:assets.middle",
            "first:assets.last",
            "cs:assets.late",
            "first:assets.changed",
        ],
        "asset postprocessors must interleave by ExecutionOrder across C# and linked Rust"
    );
    let console = services.session().borrow().snapshot().console_entries;
    assert!(console.iter().any(|entry| entry.message.contains("cs refused assets")));
    assert!(
        console
            .iter()
            .any(|entry| entry.message.contains("fixture refused assets"))
    );

    services.shutdown_with_host();
}
