use std::{fs, path::Path};

use acacia_test::{TestHost, TestLanguage};
use acacia_test_runner::{TestRunRequest, TestRuntime};

use crate::support::project as project_support;
use acacia_test_runner::stage_fresh_import_worker;

const ABI_CASES: usize = 3;

#[test]
#[ignore = "compiles C# and reads audio ABI results back in the production script host"]
fn managed_audio_abi_reads_back_through_the_production_runtime() {
    let directory = project_support::QualificationDirectory::new(
        "ACACIA_AUDIO_ABI_TEST_PROJECT",
        "audio-acceptance",
    );
    let project = &directory.project;
    super::super::write_project(project);
    super::add_to_project(project);
    add_abi_to_project(project);
    let runner = project_support::runner();
    let discovered = runner
        .discover(project, Default::default())
        .expect("discover the ABI cases beside the audio acceptance cases");
    assert_eq!(discovered.len(), 4 + ABI_CASES, "{discovered:#?}");
    stage_fresh_import_worker(project);
    super::import_assets(project);
    let mut request = TestRunRequest::new(project);
    request.host = Some(TestHost::App);
    request.runtime = TestRuntime::Default;
    request.tags = vec!["audio".into(), "abi".into()];
    let report = runner
        .run(&request, |_| {})
        .expect("run the managed audio ABI cases");
    assert_eq!(report.results.len(), ABI_CASES, "{report:#?}");
    for result in &report.results {
        assert_eq!(result.descriptor.language, TestLanguage::Csharp);
        assert!(result.passed(), "{result:#?}");
    }
    let observation = |name: &str| {
        report
            .results
            .iter()
            .flat_map(|result| &result.observations)
            .find(|item| item.name == name)
            .unwrap_or_else(|| panic!("missing {name}: {report:#?}"))
            .value
            .clone()
    };
    let hdr = observation("bus_hdr");
    for field in ["window_rendered", "refused_window_kept", "cleared_rendered"] {
        assert_eq!(hdr[field], true, "{field}: {hdr}");
    }
    let trigger = observation("music_trigger");
    for field in ["pending_read", "start_sample_read", "error_read"] {
        assert_eq!(trigger[field], true, "{field}: {trigger}");
    }
    let material = observation("bank_material");
    for field in ["kind_read", "identity_kept", "inspected"] {
        assert_eq!(material[field], true, "{field}: {material}");
    }
}

// Kept out of add_to_project so the shared acceptance project keeps its case count. The App host
// is built with input and dispatches its controls, which a managed build without the package
// refuses.
fn add_abi_to_project(project: &Path) {
    let manifest = project.join("acacia.toml");
    let source = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        source.replace(
            "\"acacia-script-cs\"",
            "\"acacia-script-cs\", \"acacia-input\"",
        ),
    )
    .unwrap();
    fs::write(
        project.join("assets/scripts/csharp/Tests/ManagedHdr.cs"),
        include_str!("ManagedHdr.cs"),
    )
    .unwrap();
    fs::write(
        project.join("assets/scripts/csharp/Tests/ManagedMusicTrigger.cs"),
        include_str!("ManagedMusicTrigger.cs"),
    )
    .unwrap();
    fs::write(
        project.join("assets/audio/music_trigger_event.acaciadata"),
        include_str!("music_trigger_event.acaciadata"),
    )
    .unwrap();
    fs::write(
        project.join("assets/scripts/csharp/Tests/ManagedBankMaterial.cs"),
        include_str!("ManagedBankMaterial.cs"),
    )
    .unwrap();
    fs::write(
        project.join("assets/audio/bank_material.acaciadata"),
        include_str!("bank_material.acaciadata"),
    )
    .unwrap();
}
