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
    assert!(output.contains("[build 1/16] rendering: compile shader library"));
    assert!(output.contains("[build 2/16] runtime: compile engine runtime"));
    assert!(output.contains("[build 3/16] player: measure bundle size"));
}

#[test]
fn failed_stage_is_named_and_does_not_advance_progress() {
    let mut output = Vec::new();
    let error = {
        let mut progress = BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT);

        let error = progress
            .run(BuildStage::ImportAssets, || {
                Err::<(), _>(CliError::Other("fixture failure".to_string()))
            })
            .unwrap_err();
        progress.run(BuildStage::ImportAssets, || Ok(())).unwrap();
        error
    };
    assert_eq!(error.to_string(), "fixture failure");

    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("[build 1/15] assets: failed after"));
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("[build 1/15] assets:"))
            .count(),
        4
    );
}
