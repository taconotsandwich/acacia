//! The build processors and asset postprocessors of the host's processor
//! test, which run while the `processors` part is on: each logs to
//! `calls.txt`, and the project's `control` file names the stage one of
//! them refuses.

use acacia_editor_rs::{
    AssetChanges, AssetPostprocessor, BuildPipeline, BuildPipelineError, BuildProcessor, BuildProfile, BuildProfileId,
    BuildReport, BuildResultKind, EditorContext, EditorContextError, EditorEventKind, asset_postprocessor,
    build_processor, menu_item, on_code_initializing,
};

use crate::record::{part, read, record};

type Outcome = Result<(), Box<dyn std::error::Error + Send + Sync>>;

fn on() -> bool {
    part("processors")
}

fn fail(stage: &str) -> Outcome {
    if read("control") == stage {
        Err(format!("fixture refused {stage}").into())
    } else {
        Ok(())
    }
}

#[derive(Default)]
struct First {
    used: bool,
}

#[build_processor(order = -20)]
impl BuildProcessor for First {
    fn on_preprocess_build(&mut self, profile: &BuildProfile) -> Outcome {
        if !on() {
            return Ok(());
        }
        assert!(!self.used);
        self.used = true;
        assert_eq!(profile.id.to_string(), "linux-dev");
        record("pre.first");
        if read("control") == "recursive" {
            assert!(matches!(
                BuildPipeline::build(&BuildProfileId("linux-dev".into()), None),
                Err(BuildPipelineError::EditorContext(EditorContextError::HostRejected {
                    message,
                    ..
                })) if message.contains("already running")
            ));
        }
        Ok(())
    }

    fn on_postprocess_build(&mut self, report: &BuildReport) -> Outcome {
        if !on() {
            return Ok(());
        }
        assert!(!self.used);
        assert_eq!(report.profile.to_string(), "linux-dev");
        record("post.first");
        Ok(())
    }
}

#[asset_postprocessor(order = -20)]
impl AssetPostprocessor for First {
    fn on_postprocess_all_assets(&mut self, changes: &AssetChanges) -> Outcome {
        if !on() {
            return Ok(());
        }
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
    fn on_preprocess_build(&mut self, _: &BuildProfile) -> Outcome {
        if !on() {
            return Ok(());
        }
        record("pre.refuse");
        fail("pre")
    }

    fn on_postprocess_build(&mut self, _: &BuildReport) -> Outcome {
        if !on() {
            return Ok(());
        }
        record("post.refuse");
        fail("post")
    }
}

#[asset_postprocessor(order = -10)]
impl AssetPostprocessor for Refuse {
    fn on_postprocess_all_assets(&mut self, _: &AssetChanges) -> Outcome {
        if !on() {
            return Ok(());
        }
        record("assets.refuse");
        fail("assets")
    }
}

#[derive(Default)]
struct Last;

#[build_processor(order = 10)]
impl BuildProcessor for Last {
    fn on_preprocess_build(&mut self, _: &BuildProfile) -> Outcome {
        if on() {
            record("pre.last");
        }
        Ok(())
    }

    fn on_postprocess_build(&mut self, _: &BuildReport) -> Outcome {
        if on() {
            record("post.last");
        }
        Ok(())
    }
}

#[asset_postprocessor(order = 10)]
impl AssetPostprocessor for Last {
    fn on_postprocess_all_assets(&mut self, _: &AssetChanges) -> Outcome {
        if on() {
            record("assets.last");
        }
        Ok(())
    }
}

#[on_code_initializing]
fn processor_events() {
    if !on() {
        return;
    }
    let events = EditorContext::current().unwrap().events;
    events
        .subscribe(EditorEventKind::BuildStarted, |_| record("build.started"))
        .unwrap();
    events
        .subscribe(EditorEventKind::BuildFinished, |_| record("build.finished"))
        .unwrap();
    events
        .subscribe(EditorEventKind::AssetsChanged, |_| record("assets.changed"))
        .unwrap();
}

#[menu_item("Fixture/Build From Rust")]
fn build_from_rust() {
    let report = BuildPipeline::build(&BuildProfileId("linux-dev".into()), None).unwrap();
    assert_eq!(report.result, BuildResultKind::Succeeded);
    assert!(report.errors.is_empty());
    record("build.returned");
}
