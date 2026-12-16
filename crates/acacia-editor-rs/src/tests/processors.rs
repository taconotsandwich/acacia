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
    crate::build::run_preprocessor::<DefaultAot>(
        r#"{"build":{"target":"linux","profile":"release","label":"Linux","outputPath":"","startupNodeAsset":"","aot":null}}"#,
    )
    .unwrap();
}

#[linkme::distributed_slice(EDITOR_DECLARATIONS)]
#[linkme(crate = acacia_script_host::export::linkme)]
static PROCESSOR: EditorDeclaration = EditorDeclaration {
    plugin: env!("CARGO_CRATE_NAME"),
    kind: EditorDeclarationKind::BuildProcessor(EditorBuildProcessor {
        type_name: "fixture.processor",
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
        assert_eq!(arguments["build"]["target"], "linux");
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
        "target": "linux", "profile": "dev", "label": "Linux",
        "outputPath": "out/linux", "startupNodeAsset": "", "aot": false
    });
    assert_eq!(
        session
            .call("buildProcessors", &json!({"stage": "preprocess", "build": build}))
            .unwrap(),
        json!([])
    );
    assert_eq!(
        session
            .call(
                "buildProcessors",
                &json!({"stage": "postprocess", "build": build, "result": "succeeded", "durationMs": 4, "errors": []})
            )
            .unwrap(),
        json!([])
    );
    let changes = json!([{
        "kind": "imported", "asset": "00000000-0000-0000-0000-000000000001",
        "path": "assets/a.png", "oldPath": null
    }]);
    assert_eq!(session.call("assetPostprocessors", &changes).unwrap(), json!([]));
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
fn typed_processors_are_fresh_ordered_and_use_the_stage_failure_policy() {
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
        "target": "linux", "profile": "dev", "label": "Linux",
        "outputPath": "out/linux", "startupNodeAsset": "", "aot": false
    });
    let preprocess = json!({"stage": "preprocess", "build": build});
    assert_eq!(session.call("buildProcessors", &preprocess).unwrap(), json!([]));
    assert_eq!(
        calls.borrow().as_slice(),
        ["typed.stamp.pre", "typed.refuse.pre", "typed.archive.pre"]
    );
    calls.borrow_mut().clear();
    fail.set(true);
    let failures = session.call("buildProcessors", &preprocess).unwrap();
    assert_eq!(failures.as_array().unwrap().len(), 1);
    assert!(failures[0].as_str().unwrap().contains("preprocess refused"));
    assert_eq!(calls.borrow().as_slice(), ["typed.stamp.pre", "typed.refuse.pre"]);
    calls.borrow_mut().clear();
    let failures = session.call("buildProcessors", &json!({"stage": "postprocess", "build": build, "result": "failed", "durationMs": 4, "errors": ["build error"]})).unwrap();
    assert_eq!(failures.as_array().unwrap().len(), 1);
    assert_eq!(
        calls.borrow().as_slice(),
        ["typed.stamp.post", "typed.refuse.post", "typed.archive.post"]
    );
    calls.borrow_mut().clear();
    let failures = session
        .call(
            "assetPostprocessors",
            &json!([{
                "kind": "imported", "asset": "00000000-0000-0000-0000-000000000001",
                "path": "assets/a.png", "oldPath": null
            }]),
        )
        .unwrap();
    assert_eq!(failures.as_array().unwrap().len(), 1);
    assert_eq!(
        calls.borrow().as_slice(),
        ["typed.stamp.assets", "typed.refuse.assets", "typed.archive.assets"]
    );
}
