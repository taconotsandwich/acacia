use super::*;

#[test]
fn progress_reports_component_boundaries_and_optional_measurement() {
    let mut output = Vec::new();
    let stages = {
        let mut progress = BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT + 1);

        progress.run(BuildStage::CompileShaders, || Ok(())).unwrap();
        progress.run(BuildStage::CompileRuntime, || Ok(())).unwrap();
        progress.run(BuildStage::MeasureBundle, || Ok(())).unwrap();
        progress.into_stages()
    };

    assert_eq!(stages.len(), 3);
    assert_eq!(stages[0].stage, "compile_shaders");
    assert_eq!(stages[0].component, "rendering");
    assert_eq!(stages[0].action, "compile shader library");
    assert!(stages[0].duration_ms >= 0.0);
    assert_eq!(stages[1].stage, "compile_runtime");
    assert_eq!(stages[2].stage, "measure_bundle");

    let output = String::from_utf8(output).unwrap();
    let total = PLAYER_BUILD_STAGE_COUNT + 1;
    assert!(output.contains(&format!("[build 1/{total}] rendering: compile shader library")));
    assert!(output.contains(&format!("[build 2/{total}] runtime: compile engine runtime")));
    assert!(output.contains(&format!("[build 3/{total}] player: measure bundle size")));
}

#[test]
fn failed_stage_is_named_and_does_not_advance_progress() {
    let mut output = Vec::new();
    let error = {
        let mut progress = BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT);

        let error = progress
            .run(BuildStage::ImportAssets, || {
                Err::<(), _>(BuildError::Io(std::io::Error::other("fixture failure")))
            })
            .unwrap_err();
        progress.run(BuildStage::ImportAssets, || Ok(())).unwrap();
        error
    };
    assert_eq!(error.to_string(), "fixture failure");

    let output = String::from_utf8(output).unwrap();
    let prefix = format!("[build 1/{PLAYER_BUILD_STAGE_COUNT}] assets:");
    assert!(output.contains(&format!("{prefix} failed after")));
    assert_eq!(output.lines().filter(|line| line.starts_with(&prefix)).count(), 4);
}
