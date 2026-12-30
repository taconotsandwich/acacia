use crate::{EditorContext, EditorEventKind, EditorPluginSession, json};
use acacia_script_host::export::linkme;
use acacia_script_host::{
    editor::EDITOR_CALLBACKS, editor::EDITOR_DECLARATIONS, editor::EditorBuildProcessor, editor::EditorCallback,
    editor::EditorDeclaration, editor::EditorDeclarationKind,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn typed_processors_preserve_the_platform_default_aot_choice() {
    #[derive(Default)]
    struct DefaultAot;
    impl BuildProcessor for DefaultAot {
        fn on_preprocess_build(
            &mut self,
            profile: &BuildProfile,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            assert!(serde_json::to_value(profile).unwrap()["aot"].is_null());
            Ok(())
        }
    }
    let payload = json!({
        "build": {
            "id": "linux-release",
            "name": "Linux",
            "target": "Linux",
            "configuration": "Release",
            "role": "client",
            "outputPath": "",
            "startupNodeAsset": "",
            "development": false,
            "aot": null
        }
    });
    crate::build::run_preprocessor::<DefaultAot>(&payload.to_string()).unwrap();
}

#[test]
fn postprocessor_receives_executable_path_warnings_stages_and_bundle_size() {
    use std::time::Duration;
    #[derive(Default)]
    struct Inspect;
    impl BuildProcessor for Inspect {
        fn on_postprocess_build(
            &mut self,
            report: &BuildReport,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            assert_eq!(report.profile.0, "linux-release-server");
            assert_eq!(report.result, crate::BuildResultKind::Succeeded);
            assert_eq!(report.output_path, "out/linux");
            assert_eq!(report.executable_path.as_deref(), Some("out/linux/server"));
            assert_eq!(report.duration, Duration::from_millis(1250));
            assert_eq!(report.warnings, ["unused material pass"]);
            assert_eq!(report.stages.len(), 1);
            assert_eq!(report.stages[0].stage, "compile_runtime");
            assert_eq!(report.stages[0].duration, Duration::from_millis(950));
            let size = report.bundle_size.as_ref().expect("bundle size preserved");
            assert_eq!(size.static_lib_bytes, Some(256));
            assert_eq!(size.groups.len(), 1);
            assert_eq!(size.groups[0].name, "groups/default.group");
            Ok(())
        }
    }
    let payload = json!({
        "stage": "postprocess",
        "report": {
            "profile": "linux-release-server",
            "result": "Succeeded",
            "outputPath": "out/linux",
            "executablePath": "out/linux/server",
            "durationMs": 1250.0,
            "warnings": ["unused material pass"],
            "errors": [],
            "stages": [{
                "stage": "compile_runtime",
                "component": "runtime",
                "action": "compile engine runtime",
                "durationMs": 950.0
            }],
            "bundleSize": {
                "root": "out/linux",
                "exeBytes": 4096,
                "staticLibBytes": 256,
                "scriptsBytes": 2048,
                "dataBytes": 1024,
                "groups": [{"name": "groups/default.group", "bytes": 512}],
                "otherBytes": 128,
                "totalBytes": 7552
            }
        }
    });
    crate::build::run_postprocessor::<Inspect>(&payload.to_string()).unwrap();

    for (result, duration_ms) in [("Bogus", 1.0), ("Succeeded", -1.0)] {
        let bad = json!({
            "stage": "postprocess",
            "report": {
                "profile": "linux-dev",
                "result": result,
                "outputPath": "",
                "durationMs": duration_ms,
                "warnings": [],
                "errors": []
            }
        });
        assert!(
            crate::build::run_postprocessor::<Inspect>(&bad.to_string()).is_err(),
            "{bad}"
        );
    }
    for (target, configuration, role) in [
        ("Mars", "Debug", "client"),
        ("Linux", "Shipping", "client"),
        ("Linux", "Debug", "spectator"),
    ] {
        let bad = json!({
            "build": {
                "id": "linux-dev",
                "name": "Linux",
                "target": target,
                "configuration": configuration,
                "role": role,
                "outputPath": "",
                "startupNodeAsset": "",
                "development": true,
                "aot": null
            }
        });
        assert!(
            crate::build::run_preprocessor::<Inspect>(&bad.to_string()).is_err(),
            "{bad}"
        );
    }
}

#[linkme::distributed_slice(EDITOR_DECLARATIONS)]
#[linkme(crate = acacia_script_host::export::linkme)]
static PROCESSOR: EditorDeclaration = EditorDeclaration {
    plugin: env!("CARGO_CRATE_NAME"),
    kind: EditorDeclarationKind::BuildProcessor(EditorBuildProcessor {
        type_name: "fixture.processor",
        order: 0,
    }),
};

fn record(phase: &str) {
    EditorContext::current()
        .unwrap()
        .invoke("fixture.processor", json!({"phase": phase}))
        .unwrap();
}

#[linkme::distributed_slice(EDITOR_CALLBACKS)]
#[linkme(crate = acacia_script_host::export::linkme)]
static PREPROCESS: EditorCallback = EditorCallback {
    plugin: env!("CARGO_CRATE_NAME"),
    order: 0,
    kind: "buildPreprocess",
    type_name: "fixture.processor",
    method: "preprocess",
    invoke: |arguments| {
        let arguments: crate::Value = serde_json::from_str(arguments).unwrap();
        assert_eq!(arguments["build"]["target"], "Linux");
        record("preprocess");
        Ok(String::new())
    },
};

#[linkme::distributed_slice(EDITOR_CALLBACKS)]
#[linkme(crate = acacia_script_host::export::linkme)]
static POSTPROCESS: EditorCallback = EditorCallback {
    plugin: env!("CARGO_CRATE_NAME"),
    order: 0,
    kind: "buildPostprocess",
    type_name: "fixture.processor",
    method: "postprocess",
    invoke: |_| {
        record("postprocess");
        Ok(String::new())
    },
};

#[linkme::distributed_slice(EDITOR_CALLBACKS)]
#[linkme(crate = acacia_script_host::export::linkme)]
static ASSETS: EditorCallback = EditorCallback {
    plugin: env!("CARGO_CRATE_NAME"),
    order: 0,
    kind: "assetPostprocess",
    type_name: "fixture.assets",
    method: "assets",
    invoke: |_| {
        record("assets");
        EditorContext::current()
            .unwrap()
            .events
            .subscribe(EditorEventKind::AssetsChanged, |_| record("assetsEvent"))
            .unwrap();
        Ok(String::new())
    },
};

#[test]
fn rust_build_and_asset_processors_run_before_the_changed_event() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&calls);
    let session = EditorPluginSession::new(move |route, arguments| {
        assert_eq!(route, "fixture.processor");
        let phase = arguments["phase"].as_str().unwrap();
        if phase.starts_with("typed.") {
            return Ok(json!(false));
        }
        heard.borrow_mut().push(phase.to_owned());
        Ok(json!(null))
    });
    let build = json!({
        "id": "linux-dev", "name": "Linux", "target": "Linux", "configuration": "Debug",
        "role": "client", "outputPath": "out/linux", "startupNodeAsset": "", "development": true, "aot": false
    });
    assert_eq!(
        session
            .call(
                "buildProcessors",
                &json!({"stage": "preprocess", "build": build, "processor": "fixture.processor"}),
            )
            .unwrap(),
        json!([])
    );
    let report = json!({
        "profile": "linux-dev", "result": "Succeeded", "outputPath": "out/linux",
        "durationMs": 4, "warnings": [], "errors": []
    });
    assert_eq!(
        session
            .call(
                "buildProcessors",
                &json!({"stage": "postprocess", "report": report, "processor": "fixture.processor"}),
            )
            .unwrap(),
        json!([])
    );
    let changes = json!([{
        "kind": "imported", "asset": "00000000-0000-0000-0000-000000000001",
        "path": "assets/a.png", "oldPath": null
    }]);
    assert_eq!(
        session
            .call(
                "assetPostprocessors",
                &json!({"changes": changes, "processor": "fixture.assets"}),
            )
            .unwrap(),
        json!([])
    );
    session
        .call("event", &json!({"kind": "assetsChanged", "changes": changes}))
        .unwrap();
    assert_eq!(*calls.borrow(), ["preprocess", "postprocess", "assets", "assetsEvent"]);
}

use crate::{
    AssetChangeKind, AssetChanges, AssetPostprocessor, BuildConfiguration, BuildProcessor, BuildProfile, BuildReport,
    BuildTarget, asset_postprocessor, build_processor,
};

fn typed(phase: &str) -> Result<bool, crate::EditorContextError> {
    Ok(EditorContext::current()?
        .invoke("fixture.processor", json!({"phase": phase}))?
        .as_bool()
        .unwrap_or(false))
}

#[derive(Default)]
struct Stamp {
    calls: u32,
}
#[build_processor(order = -20)]
impl BuildProcessor for Stamp {
    fn on_preprocess_build(&mut self, profile: &BuildProfile) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert_eq!(self.calls, 0);
        self.calls += 1;
        assert_eq!(profile.target, BuildTarget::Linux);
        assert_eq!(profile.configuration, BuildConfiguration::Debug);
        assert_eq!(profile.id.to_string(), "linux-dev");
        assert_eq!(profile.output_path, "out/linux");
        typed("typed.stamp.pre")?;
        Ok(())
    }
    fn on_postprocess_build(&mut self, report: &BuildReport) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert_eq!(self.calls, 0);
        assert_eq!(report.duration, std::time::Duration::from_millis(4));
        assert_eq!(report.output_path, "out/linux");
        typed("typed.stamp.post")?;
        Ok(())
    }
}
#[asset_postprocessor(order = -20)]
impl AssetPostprocessor for Stamp {
    fn on_postprocess_all_assets(
        &mut self,
        changes: &AssetChanges,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert_eq!(self.calls, 0);
        assert_eq!(changes.changes.len(), 1);
        assert_eq!(changes.changes[0].kind, AssetChangeKind::Imported);
        assert_eq!(changes.changes[0].path, "assets/a.png");
        typed("typed.stamp.assets")?;
        Ok(())
    }
}

#[derive(Default)]
struct Refuse;
#[build_processor(order = -10)]
impl BuildProcessor for Refuse {
    fn on_preprocess_build(&mut self, _profile: &BuildProfile) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if typed("typed.refuse.pre")? {
            return Err("preprocess refused".into());
        }
        Ok(())
    }
    fn on_postprocess_build(&mut self, _report: &BuildReport) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if typed("typed.refuse.post")? {
            return Err("postprocess refused".into());
        }
        Ok(())
    }
}
#[asset_postprocessor(order = -10)]
impl AssetPostprocessor for Refuse {
    fn on_postprocess_all_assets(
        &mut self,
        _changes: &AssetChanges,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if typed("typed.refuse.assets")? {
            return Err("asset processing refused".into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct Archive;
#[build_processor(order = 10)]
impl BuildProcessor for Archive {
    fn on_preprocess_build(&mut self, _profile: &BuildProfile) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        typed("typed.archive.pre")?;
        Ok(())
    }
    fn on_postprocess_build(&mut self, _report: &BuildReport) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        typed("typed.archive.post")?;
        Ok(())
    }
}
#[asset_postprocessor(order = 10)]
impl AssetPostprocessor for Archive {
    fn on_postprocess_all_assets(
        &mut self,
        _changes: &AssetChanges,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        typed("typed.archive.assets")?;
        Ok(())
    }
}

#[test]
fn typed_processors_declare_order_run_selected_instances_and_require_selector() {
    let stamp_name = concat!(module_path!(), "::Stamp");
    let refuse_name = concat!(module_path!(), "::Refuse");
    let archive_name = concat!(module_path!(), "::Archive");

    // Declaration order preserves ExecutionOrder for both build processors and asset postprocessors.
    let scope = crate::plugins::PluginScope::default();
    let document = acacia_script_host::editor::document::declarations_from(&scope.declaration_values(), scope.level());
    let build_names: Vec<_> = document
        .build_processors
        .iter()
        .filter(|entry| [stamp_name, refuse_name, archive_name].contains(&entry.type_name.as_str()))
        .map(|entry| (entry.type_name.as_str(), entry.order))
        .collect();
    assert_eq!(build_names, [(stamp_name, -20), (refuse_name, -10), (archive_name, 10)]);
    let asset_names: Vec<_> = document
        .asset_postprocessors
        .iter()
        .filter(|entry| [stamp_name, refuse_name, archive_name].contains(&entry.type_name.as_str()))
        .map(|entry| (entry.type_name.as_str(), entry.order))
        .collect();
    assert_eq!(asset_names, [(stamp_name, -20), (refuse_name, -10), (archive_name, 10)]);

    let calls = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&calls);
    let fail = Rc::new(std::cell::Cell::new(false));
    let read = Rc::clone(&fail);
    let session = EditorPluginSession::new(move |route, arguments| {
        assert_eq!(route, "fixture.processor");
        let phase = arguments["phase"].as_str().unwrap();
        if phase.starts_with("typed.") {
            heard.borrow_mut().push(phase.to_owned());
        }
        Ok(json!(read.get()))
    });
    let build = json!({
        "id": "linux-dev", "name": "Linux", "target": "Linux", "configuration": "Debug",
        "role": "client", "outputPath": "out/linux", "startupNodeAsset": "", "development": true, "aot": false
    });
    let failed_report = json!({
        "profile": "linux-dev", "result": "Failed", "outputPath": "out/linux",
        "durationMs": 4, "warnings": [], "errors": ["build error"]
    });
    let changes = json!([{
        "kind": "imported", "asset": "00000000-0000-0000-0000-000000000001",
        "path": "assets/a.png", "oldPath": null
    }]);

    // Running each processor by selector constructs a fresh instance and runs only that processor.
    for (name, _) in &build_names {
        assert_eq!(
            session
                .call(
                    "buildProcessors",
                    &json!({"stage": "preprocess", "build": build, "processor": name}),
                )
                .unwrap(),
            json!([])
        );
    }
    assert_eq!(
        calls.borrow().as_slice(),
        ["typed.stamp.pre", "typed.refuse.pre", "typed.archive.pre"]
    );

    calls.borrow_mut().clear();
    fail.set(true);
    let pre_fail = session
        .call(
            "buildProcessors",
            &json!({"stage": "preprocess", "build": build, "processor": refuse_name}),
        )
        .unwrap();
    assert_eq!(pre_fail.as_array().unwrap().len(), 1);
    assert!(pre_fail[0].as_str().unwrap().contains("preprocess refused"));
    let post_fail = session
        .call(
            "buildProcessors",
            &json!({"stage": "postprocess", "report": failed_report, "processor": refuse_name}),
        )
        .unwrap();
    assert_eq!(post_fail.as_array().unwrap().len(), 1);
    assert!(post_fail[0].as_str().unwrap().contains("postprocess refused"));
    let asset_fail = session
        .call(
            "assetPostprocessors",
            &json!({"changes": changes, "processor": refuse_name}),
        )
        .unwrap();
    assert_eq!(asset_fail.as_array().unwrap().len(), 1);
    assert!(asset_fail[0].as_str().unwrap().contains("asset processing refused"));
    assert_eq!(
        calls.borrow().as_slice(),
        ["typed.refuse.pre", "typed.refuse.post", "typed.refuse.assets"]
    );

    calls.borrow_mut().clear();
    fail.set(false);
    assert_eq!(
        session
            .call(
                "buildProcessors",
                &json!({"stage": "preprocess", "build": build, "processor": archive_name}),
            )
            .unwrap(),
        json!([])
    );
    assert_eq!(
        session
            .call(
                "buildProcessors",
                &json!({"stage": "postprocess", "report": failed_report, "processor": archive_name}),
            )
            .unwrap(),
        json!([])
    );
    assert_eq!(
        session
            .call(
                "assetPostprocessors",
                &json!({"changes": changes, "processor": archive_name}),
            )
            .unwrap(),
        json!([])
    );
    assert_eq!(
        calls.borrow().as_slice(),
        ["typed.archive.pre", "typed.archive.post", "typed.archive.assets"]
    );

    let missing = session
        .call(
            "buildProcessors",
            &json!({"stage": "preprocess", "build": build, "processor": "missing::Processor"}),
        )
        .unwrap();
    assert_eq!(missing.as_array().unwrap().len(), 1);
    assert!(missing[0].as_str().unwrap().contains("missing::Processor"));

    // Missing/null/invalid processor selectors and bare-array asset payloads are refused.
    for bad in [
        json!({"stage": "preprocess", "build": build}),
        json!({"stage": "preprocess", "build": build, "processor": null}),
        json!({"stage": "preprocess", "build": build, "processor": 42}),
        json!({"stage": "preprocess", "build": build, "processor": "   "}),
    ] {
        assert!(session.call("buildProcessors", &bad).is_err(), "{bad}");
    }
    for bad in [
        changes.clone(),
        json!({"changes": changes}),
        json!({"changes": changes, "processor": null}),
        json!({"changes": changes, "processor": 42}),
    ] {
        assert!(session.call("assetPostprocessors", &bad).is_err(), "{bad}");
    }
}
