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
    assert!(stages[0].duration >= std::time::Duration::ZERO);
    assert_eq!(stages[1].stage, "compile_runtime");
    assert_eq!(stages[2].stage, "measure_bundle");

    let output = String::from_utf8(output).unwrap();
    let total = PLAYER_BUILD_STAGE_COUNT + 1;
    assert!(output.contains(&format!("[build 1/{total}] rendering: compile shader library")));
    assert!(output.contains(&format!("[build 2/{total}] runtime: compile engine runtime")));
    assert!(output.contains(&format!("[build 3/{total}] player: measure bundle size")));
}

#[test]
fn a_canceled_build_starts_no_further_stage() {
    let cancellation = Arc::new(AtomicBool::new(false));
    let mut output = Vec::new();
    let mut progress = BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT);
    progress.cancellation = Some(Arc::clone(&cancellation));

    let imported = progress
        .run(BuildStage::ImportAssets, || {
            cancellation.store(true, Ordering::Release);
            Ok("import service")
        })
        .unwrap();
    assert_eq!(imported, "import service");
    let error = progress
        .run(BuildStage::MergePackageAssets, || -> Result<(), BuildError> {
            panic!("a canceled build started another stage")
        })
        .unwrap_err();
    assert!(error.is_canceled());
    assert!(
        error.to_string().starts_with("merge package assets: canceled"),
        "{error}"
    );
    let stages: Vec<_> = progress.into_stages().into_iter().map(|stage| stage.stage).collect();
    assert_eq!(stages, ["import_assets"]);
}

#[test]
fn a_canceled_stage_is_not_reported_as_failed() {
    let mut output = Vec::new();
    BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT)
        .run(BuildStage::CompileRuntime, || {
            check_cancellation("compile", Some(&Arc::new(AtomicBool::new(true))))
        })
        .unwrap_err();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("runtime: canceled after"), "{output}");
    assert!(!output.contains("failed"), "{output}");
}

#[test]
fn failed_stage_is_named_and_does_not_advance_progress() {
    let mut output = Vec::new();
    let error = {
        let mut progress = BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT);

        let error = progress
            .run(BuildStage::ImportAssets, || {
                Err::<(), _>(BuildError::IO(std::io::Error::other("fixture failure")))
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
