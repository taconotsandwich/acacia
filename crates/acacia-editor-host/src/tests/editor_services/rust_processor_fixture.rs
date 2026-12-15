use acacia_editor_rs::{
    AssetChanges, AssetPostprocessor, BuildPipeline, BuildPipelineError, BuildProcessor, BuildProfile,
    BuildProfileId, BuildReport, BuildResultKind, EditorContextError, asset_postprocessor, build_processor,
};

fn fail(stage: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if std::fs::read_to_string(__CONTROL_PATH__).unwrap_or_default() == stage {
        Err(format!("fixture refused {stage}").into())
    } else { Ok(()) }
}

#[derive(Default)]
struct First { used: bool }
#[build_processor(order = -20)]
impl BuildProcessor for First {
    fn on_preprocess_build(&mut self, profile: &BuildProfile) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert!(!self.used);
        self.used = true;
        assert_eq!(profile.id.to_string(), "linux-dev");
        record("pre.first");
        if std::fs::read_to_string(__CONTROL_PATH__).unwrap_or_default() == "recursive" {
            assert!(matches!(
                BuildPipeline::build(&BuildProfileId("linux-dev".into()), None),
                Err(BuildPipelineError::EditorContext(EditorContextError::HostRejected(message)))
                    if message.contains("already running")
            ));
        }
        Ok(())
    }
    fn on_postprocess_build(&mut self, report: &BuildReport) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert!(!self.used);
        assert_eq!(report.profile.to_string(), "linux-dev");
        record("post.first");
        Ok(())
    }
}
#[asset_postprocessor(order = -20)]
impl AssetPostprocessor for First {
    fn on_postprocess_all_assets(
        &mut self,
        changes: &AssetChanges,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert!(!self.used);
        assert_eq!(changes.changes.len(), 1);
        record("assets.first");
        Ok(())
    }
}

#[derive(Default)]
struct Refuse;
#[build_processor(order = -10)]
impl BuildProcessor for Refuse {
    fn on_preprocess_build(&mut self, _: &BuildProfile) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        record("pre.refuse");
        fail("pre")
    }
    fn on_postprocess_build(&mut self, _: &BuildReport) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        record("post.refuse");
        fail("post")
    }
}
#[asset_postprocessor(order = -10)]
impl AssetPostprocessor for Refuse {
    fn on_postprocess_all_assets(&mut self, _: &AssetChanges) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        record("assets.refuse");
        fail("assets")
    }
}

#[derive(Default)]
struct Last;
#[build_processor(order = 10)]
impl BuildProcessor for Last {
    fn on_preprocess_build(&mut self, _: &BuildProfile) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        record("pre.last");
        Ok(())
    }
    fn on_postprocess_build(&mut self, _: &BuildReport) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        record("post.last");
        Ok(())
    }
}
#[asset_postprocessor(order = 10)]
impl AssetPostprocessor for Last {
    fn on_postprocess_all_assets(&mut self, _: &AssetChanges) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        record("assets.last");
        Ok(())
    }
}

#[on_code_initializing]
fn processor_events() {
    let events = EditorContext::current().unwrap().events;
    events.subscribe(EditorEventKind::BuildStarted, |_| record("build.started")).unwrap();
    events.subscribe(EditorEventKind::BuildFinished, |_| record("build.finished")).unwrap();
    events.subscribe(EditorEventKind::AssetsChanged, |_| record("assets.changed")).unwrap();
}

#[menu_item("Fixture/Build From Rust")]
fn build_from_rust() {
    let report = BuildPipeline::build(&BuildProfileId("linux-dev".into()), None).unwrap();
    assert_eq!(report.result, BuildResultKind::Succeeded);
    assert!(report.errors.is_empty());
    record("build.returned");
}
