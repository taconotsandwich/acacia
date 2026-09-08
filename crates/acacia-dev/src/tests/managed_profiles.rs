use super::*;
use acacia_engine_packages::managed_sources::{ManagedProjectSources, ManagedSourceGroup};

#[test]
fn default_check_requires_uncached_builds_for_the_complete_profile_matrix() {
    use crate::verify::{EvidencePolicy, HostPlatform, StepKind, StepResource, VerifyOptions};

    let options = VerifyOptions::parse(Vec::new()).unwrap();
    let steps = options.tier.steps();
    let normal = steps
        .iter()
        .find(|step| {
            step.args
                .windows(2)
                .any(|args| args == ["packages", "builds"])
        })
        .expect("default check must also exercise normal bundle builds and staging");
    assert_eq!(
        normal.args,
        ["run", "-p", "acacia-dev", "--", "packages", "builds"]
    );
    assert!(normal.no_cache);
    assert_eq!(
        normal.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert!(normal
        .scheduling_resources()
        .contains(&StepResource::DotnetOutput));
    assert!(matches!(
        normal.evidence_policy,
        EvidencePolicy::ArtifactInspection(_)
    ));
    assert!(!normal.produced_artifacts.is_empty());
}

#[test]
fn generated_source_rules_are_valid_msbuild_xml() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let catalog = ManagedSourceCatalog::load(root).unwrap();
    for project in catalog.projects {
        let generated = project.generated_props("fixture-hash");
        roxmltree::Document::parse(&generated).unwrap();
    }
}

#[test]
fn compile_hook_rejects_catalog_drift_and_invalid_custom_profile_inputs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let project = fixture();
    for file in project.all_files() {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    let catalog = root.join("catalog.toml");
    std::fs::write(&catalog, "").unwrap();
    std::fs::write(
        root.join("Sources.props"),
        project.generated_props("E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"),
    )
    .unwrap();
    let write_project = |items: &str| {
        std::fs::write(root.join("Fixture.proj"), format!(r#"<Project>
          <PropertyGroup><AcaciaEnginePackageDefines>ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION2D</AcaciaEnginePackageDefines></PropertyGroup>
          <Import Project="Sources.props" />
          <PropertyGroup><_AcaciaCatalogPath>catalog.toml</_AcaciaCatalogPath><IntermediateOutputPath>obj/</IntermediateOutputPath></PropertyGroup>
          <ItemGroup>{items}</ItemGroup>
          <Target Name="CoreCompile" />
        </Project>"#)).unwrap();
    };
    let compile = || {
        Command::new("dotnet")
            .current_dir(root)
            .args(["msbuild", "Fixture.proj", "-nologo", "-t:CoreCompile"])
            .output()
            .expect("run the MSBuild compile hook")
    };
    let reject = |message: &str| {
        let result = compile();
        let text = String::from_utf8_lossy(&result.stdout);
        assert!(
            !result.status.success(),
            "invalid source set compiled: {text}"
        );
        assert!(text.contains(message), "{text}");
    };
    write_project("");
    let valid = compile();
    assert!(
        valid.status.success(),
        "{}",
        String::from_utf8_lossy(&valid.stdout)
    );
    std::fs::write(root.join("Unclassified.cs"), "").unwrap();
    reject("Unclassified managed sources");
    std::fs::remove_file(root.join("Unclassified.cs")).unwrap();
    write_project(r#"<Compile Include="Navigation3D/Builder.cs" />"#);
    reject("Sources excluded by the selected packages cannot compile");
    write_project(r#"<Compile Remove="Navigation2D/Agent.cs" />"#);
    reject("Missing required package compile inputs");
    write_project(r#"<Compile Include="Navigation2D/Agent.cs" />"#);
    reject("Repeated managed compile inputs");
    write_project("");
    std::fs::remove_file(root.join("Navigation3D/Builder.cs")).unwrap();
    reject("Missing owned managed sources");
    std::fs::write(root.join("Navigation3D/Builder.cs"), "").unwrap();
    std::fs::write(catalog, "changed").unwrap();
    reject("Managed source catalog changed");
}

fn fixture() -> ManagedProjectSources {
    ManagedProjectSources {
        project: PROJECTS[0].into(),
        excluded_directories: Vec::new(),
        groups: vec![
            ManagedSourceGroup {
                requirements: vec![vec!["acacia-navigation2d".into()]],
                files: vec!["Navigation2D/Agent.cs".into()],
            },
            ManagedSourceGroup {
                requirements: vec![vec!["acacia-navigation3d".into()]],
                files: vec!["Navigation3D/Builder.cs".into()],
            },
        ],
    }
}

#[test]
fn evaluated_inputs_reject_wrong_package_sources_and_missing_required_sources() {
    let project = fixture();
    let expected = project.selected_files(&BTreeSet::from(["acacia-navigation2d".into()]));
    let evaluation = serde_json::from_str(
        r#"{
        "Properties": {"EnableDefaultCompileItems": "false"},
        "Items": {"Compile": [{"Identity": "Navigation3D/Builder.cs"}]}
    }"#,
    )
    .unwrap();
    let failures = msbuild::source_mismatches(&project, &expected, &evaluation);
    assert_eq!(failures.len(), 2);
    assert!(failures[0].contains("acacia-navigation3d"));
    assert!(failures[1].contains("Navigation2D/Agent.cs"));
}

#[test]
fn evaluated_inputs_accept_platform_separators_but_reject_implicit_compilation() {
    let project = fixture();
    let expected = project.selected_files(&BTreeSet::from(["acacia-navigation2d".into()]));
    let mut evaluation: msbuild::Evaluation = serde_json::from_str(
        r#"{
        "Properties": {"EnableDefaultCompileItems": "false"},
        "Items": {"Compile": [{"Identity": "Navigation2D\\Agent.cs"}]}
    }"#,
    )
    .unwrap();
    assert!(msbuild::source_mismatches(&project, &expected, &evaluation).is_empty());
    evaluation
        .properties
        .insert("EnableDefaultCompileItems".into(), "true".into());
    assert_eq!(
        msbuild::source_mismatches(&project, &expected, &evaluation).len(),
        1
    );
}

#[test]
fn evaluated_inputs_reject_repeated_compile_items() {
    let project = fixture();
    let expected = project.selected_files(&BTreeSet::from(["acacia-navigation2d".into()]));
    let evaluation = serde_json::from_str(r#"{
        "Properties": {"EnableDefaultCompileItems": "false"},
        "Items": {"Compile": [{"Identity": "Navigation2D/Agent.cs"}, {"Identity": "Navigation2D/Agent.cs"}]}
    }"#).unwrap();
    let failures = msbuild::source_mismatches(&project, &expected, &evaluation);
    assert_eq!(failures.len(), 1);
    assert!(failures[0].contains("repeated compile input"));
}
