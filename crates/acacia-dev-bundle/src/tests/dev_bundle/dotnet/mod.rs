use super::*;

#[test]
fn managed_editor_bundle_does_not_copy_the_build_machine_hostfxr_marker() {
    let temp = tempfile::tempdir().unwrap();
    let editor_dir = temp.path().join("managed-editor");
    let bundle_dir = temp.path().join("bundle");
    std::fs::create_dir_all(&editor_dir).unwrap();
    for name in [
        "Acacia.Editor.dll",
        "Acacia.Editor.deps.json",
        "Acacia.Editor.runtimeconfig.json",
    ] {
        std::fs::write(editor_dir.join(name), name).unwrap();
    }
    std::fs::write(
        editor_dir.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        "/build-machine/private/libhostfxr\n",
    )
    .unwrap();

    copy_managed_editor_bundle(&editor_dir, &bundle_dir).unwrap();

    assert!(bundle_dir.join("Acacia.Editor.runtimeconfig.json").is_file());
    assert!(
        !bundle_dir
            .join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE)
            .exists()
    );
}

fn write_file(root: &Path, path: &str, contents: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn root_name(root: &Path, build: &ManagedBuild<'_>, editor: bool) -> String {
    let output_root = build.engine_settings(editor).output_root(root);
    output_root.strip_prefix(root).unwrap().to_str().unwrap().to_string()
}

fn write_outputs(root: &Path, output_root: &str, config: &str, build: &str) {
    write_file(
        root,
        &format!("{output_root}/bin/Acacia.Engine/{config}/net10.0/Acacia.Engine.dll"),
        build,
    );
    for name in [
        "Acacia.Editor.dll",
        "Acacia.Editor.deps.json",
        "Acacia.Editor.runtimeconfig.json",
    ] {
        write_file(
            root,
            &format!("{output_root}/bin/Acacia.Editor/{config}/net10.0/{name}"),
            build,
        );
    }
}

fn write_tools(root: &Path) {
    write_file(
        root,
        "target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0/Acacia.SourceGenerator.dll",
        "generator",
    );
    write_file(
        root,
        "target/dotnet/bin/Acacia.Weaver/Debug/net10.0/Acacia.Weaver.dll",
        "weaver",
    );
}

#[test]
fn a_selection_bundle_takes_the_engine_and_editor_its_build_wrote_apart() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let selection = "ACACIA_ENGINE_PACKAGE_ACACIA_UI";
    let selected = ManagedBuild {
        config: "Debug",
        defines: selection,
    };
    let selected_root = root_name(root, &selected, true);
    assert_ne!(selected_root, "target/dotnet");
    for (output_root, build) in [("target/dotnet", "whole"), (selected_root.as_str(), "selection")] {
        write_outputs(root, output_root, "Debug", build);
    }
    write_tools(root);

    let bundle_dir = root.join("bundle");
    for (defines, build) in [("", "whole"), (selection, "selection")] {
        let managed = ManagedBuild {
            config: "Debug",
            defines,
        };
        copy_dotnet_bundle(root, &bundle_dir, managed, &[BundleArtifact::ManagedEditor]).unwrap();
        let read = |name: &str| std::fs::read_to_string(bundle_dir.join(name)).unwrap();
        for name in ["Acacia.Engine.dll", "Acacia.Editor.dll", "Acacia.Editor.deps.json"] {
            assert_eq!(read(name), build, "{name} for the defines `{defines}`");
        }
        assert_eq!(read("Acacia.SourceGenerator.dll"), "generator");
        assert_eq!(read("Acacia.Weaver.dll"), "weaver");
    }
}

#[test]
fn an_engine_only_bundle_takes_the_player_engine_not_the_whole_engines_editor_build() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let whole = ManagedBuild {
        config: "Debug",
        defines: "",
    };
    let player_root = root_name(root, &whole, false);
    assert_ne!(player_root, "target/dotnet");
    write_outputs(root, "target/dotnet", "Debug", "editor build");
    write_outputs(root, &player_root, "Debug", "player build");
    write_tools(root);

    let bundle_dir = root.join("bundle");
    copy_dotnet_bundle(root, &bundle_dir, whole, &[BundleArtifact::ManagedEngine]).unwrap();
    assert_eq!(
        std::fs::read_to_string(bundle_dir.join("Acacia.Engine.dll")).unwrap(),
        "player build"
    );
}
