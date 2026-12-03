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

#[test]
fn a_selection_bundle_takes_the_engine_and_editor_its_build_wrote_apart() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let write = |path: &str, contents: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    };
    for (output_root, build) in [("target/dotnet", "whole"), ("target/dotnet/filtered", "selection")] {
        write(
            &format!("{output_root}/bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll"),
            build,
        );
        for name in [
            "Acacia.Editor.dll",
            "Acacia.Editor.deps.json",
            "Acacia.Editor.runtimeconfig.json",
        ] {
            write(&format!("{output_root}/bin/Acacia.Editor/Debug/net10.0/{name}"), build);
        }
    }
    // The tools build without the selection's defines.
    write(
        "target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0/Acacia.SourceGenerator.dll",
        "generator",
    );
    write(
        "target/dotnet/bin/Acacia.Weaver/Debug/net10.0/Acacia.Weaver.dll",
        "weaver",
    );

    let bundle_dir = root.join("bundle");
    for (defines, build) in [("", "whole"), ("ACACIA_ENGINE_PACKAGE_ACACIA_UI", "selection")] {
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
