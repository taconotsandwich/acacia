use std::{collections::BTreeSet, fs, path::Path};

use acacia_engine_packages::managed_sources::{
    ManagedProjectSources, ManagedSourceCatalog, ManagedSourceGroup, PROJECTS,
};

use super::super::managed::{Reach, define_packages, reach};
use super::*;

fn group(requirements: &[&[&str]], files: &[&str]) -> ManagedSourceGroup {
    ManagedSourceGroup {
        requirements: requirements
            .iter()
            .map(|clause| clause.iter().map(|package| (*package).to_owned()).collect())
            .collect(),
        files: files.iter().map(|file| (*file).to_owned()).collect(),
    }
}

fn sources() -> ManagedSourceCatalog {
    ManagedSourceCatalog {
        generated_types: Vec::new(),
        projects: vec![
            ManagedProjectSources {
                project: PROJECTS[0].to_owned(),
                excluded_directories: vec!["Tests".into()],
                groups: vec![
                    group(&[], &["Acacia.cs"]),
                    group(
                        &[&["acacia-navigation2d", "acacia-navigation3d"], &["acacia-post"]],
                        &["Navigation/Common.cs"],
                    ),
                    group(&[&["acacia-input"]], &["../Shared/XxHash64.cs"]),
                ],
            },
            ManagedProjectSources {
                project: "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj".to_owned(),
                excluded_directories: Vec::new(),
                groups: vec![
                    group(&[], &["CommonTests.cs"]),
                    group(&[&["acacia-timeline"]], &["TimelineTests.cs"]),
                ],
            },
            ManagedProjectSources {
                project: "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj".to_owned(),
                excluded_directories: Vec::new(),
                groups: vec![
                    group(&[], &["CommonEditorTests.cs"]),
                    group(&[&["acacia-ui"]], &["UIEditorTests.cs"]),
                ],
            },
        ],
    }
}

fn packages(ids: &[&'static str]) -> Reach {
    Reach::Packages(ids.iter().copied().collect())
}

#[test]
fn reach_reads_the_groups_that_own_a_path() {
    let sources = sources();
    let at = |path: &str| reach(&sources, Path::new(path));
    assert_eq!(at("dotnet/Acacia/Engine/Acacia.cs"), Reach::Full);
    assert_eq!(
        at("dotnet/Acacia/Engine/Navigation/Common.cs"),
        packages(&["acacia-navigation2d", "acacia-navigation3d", "acacia-post"])
    );
    assert_eq!(at("dotnet/Acacia/Shared/XxHash64.cs"), packages(&["acacia-input"]));
    assert_eq!(at("dotnet/Acacia/Engine/Tests/CommonTests.cs"), packages(&[]));
    assert_eq!(
        at("dotnet/Acacia/Engine/Tests/TimelineTests.cs"),
        packages(&["acacia-timeline"])
    );
    assert_eq!(
        at("dotnet/Acacia/Editor/Tests/CommonEditorTests.cs"),
        packages(&["acacia-editor"])
    );
    assert_eq!(
        at("dotnet/Acacia/Editor/Tests/UIEditorTests.cs"),
        packages(&["acacia-editor", "acacia-ui"])
    );
    assert_eq!(at("dotnet/Acacia/Engine/Tests/Unmapped.cs"), Reach::Full);
    assert_eq!(at("dotnet/Acacia/Engine/Navigation/Common.cs.bak"), Reach::Full);
}

#[test]
fn define_packages_reads_whole_package_symbols_only() {
    let source = "
        #if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WATER
        #elif ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D&&ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
        #endif
        const string Name = \"XACACIA_ENGINE_PACKAGE_ACACIA_VIDEO\";
        const string Other = \"ACACIA_ENGINE_PACKAGE_ACACIA_CLOTHx\";
        const string Missing = \"ACACIA_ENGINE_PACKAGE_ACACIA_NOT_A_PACKAGE\";
    ";
    assert_eq!(
        define_packages(source),
        BTreeSet::from(["acacia-audio", "acacia-tilemap3d", "acacia-water"])
    );
    assert!(define_packages("class Plain {}").is_empty());
}

#[test]
fn derive_profile_from_paths_reads_csharp_paths_from_the_managed_catalog() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let derive = |path: &str| derive_profile_from_paths(&root, &metadata, &[path.to_owned()]).unwrap();

    let package = derive("dotnet/Acacia/Engine/Animation3D/AnimationClipAsset.cs");
    assert_eq!(package.label, "derived");
    assert!(package.enabled.contains(&"acacia-animation3d".to_owned()));
    assert!(!package.enabled.contains(&"acacia-water".to_owned()));

    let common = derive("dotnet/Acacia/Engine/Acacia.cs");
    assert_eq!(common.label, "full");
    assert!(common.full);

    let test = derive("dotnet/Acacia/Engine/Tests/TimelineTomlTextTests.cs");
    assert_eq!(test.label, "derived");
    assert!(test.enabled.contains(&"acacia-timeline".to_owned()));
    assert!(!test.full);

    let common_test = derive("dotnet/Acacia/Engine/Tests/AcaciaHttpCollection.cs");
    assert_eq!(common_test.label, "core");
    assert_eq!(common_test.enabled, ["acacia-core"]);

    let editor_test = derive("dotnet/Acacia/Editor/Tests/EditorApiSurfaceTests.Terrain2DSurfaces.cs");
    assert_eq!(editor_test.label, "derived");
    assert!(editor_test.enabled.contains(&"acacia-editor".to_owned()));
    assert!(editor_test.enabled.contains(&"acacia-terrain2d".to_owned()));
    assert!(!editor_test.enabled.contains(&"acacia-tilemap3d".to_owned()));

    let common_editor_test = derive("dotnet/Acacia/Editor/Tests/ManagedBuildProcessorsTests.cs");
    assert_eq!(common_editor_test.label, "derived");
    assert!(common_editor_test.enabled.contains(&"acacia-editor".to_owned()));
    assert!(!common_editor_test.full);

    for unmapped in [
        "dotnet/Acacia/Weaver/Weaver.cs",
        "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
        "Directory.Build.props",
    ] {
        assert!(derive(unmapped).full, "{unmapped}");
    }

    let both = derive_profile_from_paths(
        &root,
        &metadata,
        &[
            "dotnet/Acacia/Engine/Tests/TimelineTomlTextTests.cs".to_owned(),
            "crates/acacia-physics2d/src/lib.rs".to_owned(),
        ],
    )
    .unwrap();
    assert!(both.enabled.contains(&"acacia-timeline".to_owned()));
    assert!(both.enabled.contains(&"acacia-physics2d".to_owned()));
}

#[test]
fn derive_profile_from_paths_includes_package_guards_in_changed_csharp_files() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let relative = "target/acacia-dev/test-derive-define-probe.cs";
    let probe = root.join(relative);
    fs::create_dir_all(probe.parent().unwrap()).unwrap();
    fs::write(
        &probe,
        "#if ACACIA_ENGINE_PACKAGE_ACACIA_WATER\nclass Probe {}\n#endif\n",
    )
    .unwrap();
    let derived = derive_profile_from_paths(&root, &metadata, &[relative.to_owned()]).unwrap();
    let _ = fs::remove_file(&probe);
    assert_eq!(derived.label, "derived");
    assert!(derived.enabled.contains(&"acacia-water".to_owned()));
    assert!(!derived.enabled.contains(&"acacia-cloth".to_owned()));
}
