use std::fs;

use super::*;

fn canonical_tempdir() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    (temp, root)
}

fn write_file(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"").unwrap();
}

fn install(bundle: &Bundle) {
    write_file(&bundle.resources_dir().join(INSTALL_IDENTITY_FILE));
}

#[test]
fn every_tool_of_a_bundle_resolves_back_to_it() {
    let (_temp, root) = canonical_tempdir();
    for bundle in [
        Bundle::macos(root.join("acacia.app/Contents")),
        Bundle::macos(root.join("payload/Contents")),
        Bundle::prefix(root.join("tree")),
    ] {
        install(&bundle);
        for tool in Tool::ALL {
            assert_eq!(
                InstallLayout::of_executable(&bundle.tool(tool)),
                Some(InstallLayout::Bundle(bundle.clone())),
                "{tool:?} in {bundle:?}"
            );
        }
    }
}

#[test]
fn macos_tools_sit_where_the_bundle_is_staged() {
    let bundle = Bundle::macos(PathBuf::from("/A/acacia.app/Contents"));
    let helper = "/A/acacia.app/Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS";

    assert_eq!(
        bundle.tool(Tool::Launcher),
        Path::new("/A/acacia.app/Contents/MacOS/acacia-launcher-app")
    );
    assert_eq!(bundle.tool(Tool::Cli), Path::new("/A/acacia.app/Contents/MacOS/acacia"));
    assert_eq!(
        bundle.tool(Tool::ImportWorker),
        Path::new("/A/acacia.app/Contents/MacOS/acacia-import-worker")
    );
    assert_eq!(bundle.tool(Tool::Editor), Path::new(helper).join("acacia-editor-app"));
    assert_eq!(
        bundle.tool(Tool::PlayChild),
        Path::new(helper).join("acacia-play-child")
    );
    assert_eq!(bundle.dotnet_dir(), Path::new("/A/acacia.app/Contents/lib/dotnet"));
    assert_eq!(
        bundle.dotnet_sdk_source_dir(),
        Path::new("/A/acacia.app/Contents/lib/dotnet/nuget")
    );
    assert_eq!(bundle.resources_dir(), Path::new("/A/acacia.app/Contents/Resources"));
    assert_eq!(
        Bundle::prefix(PathBuf::from("/A/tree")).dotnet_sdk_source_dir(),
        Path::new("/A/tree/lib/dotnet/nuget")
    );
}

#[test]
fn an_install_carries_its_build_tools_and_a_tree_has_its_caches_beside_it() {
    let app = Bundle::macos(PathBuf::from("/A/acacia.app/Contents"));
    assert_eq!(
        app.dotnet_toolchain_dir(),
        Path::new("/A/acacia.app/Contents/lib/dotnet-toolchain")
    );
    assert_eq!(app.cache_dir(), None);

    let tree = Bundle::prefix(PathBuf::from("/A/acacia/application"));
    assert_eq!(
        tree.dotnet_toolchain_dir(),
        Path::new("/A/acacia/application/lib/dotnet-toolchain")
    );
    assert_eq!(tree.nasm_dir(), Path::new("/A/acacia/application/lib/nasm"));
    assert_eq!(tree.cache_dir(), Some(PathBuf::from("/A/acacia/engine-cache")));
}

#[test]
fn native_libraries_sit_where_each_tool_is_told_to_look() {
    let app = Bundle::macos(PathBuf::from("/A/acacia.app/Contents"));
    assert_eq!(app.native_libs_dir(), Path::new("/A/acacia.app/Contents/Frameworks"));
    for tool in [Tool::Launcher, Tool::Cli, Tool::ImportWorker] {
        assert_eq!(app.native_rpath(tool), "@executable_path/../Frameworks", "{tool:?}");
    }
    for tool in [Tool::Editor, Tool::PlayChild] {
        assert_eq!(
            app.native_rpath(tool),
            "@executable_path/../../../../../Frameworks",
            "{tool:?}"
        );
    }
    let tree = Bundle::prefix(PathBuf::from("/A/tree"));
    assert_eq!(tree.native_libs_dir(), Path::new("/A/tree/lib"));
    let origin = if cfg!(target_vendor = "apple") {
        "@executable_path/../lib"
    } else {
        "$ORIGIN/../lib"
    };
    for tool in Tool::ALL {
        assert_eq!(tree.native_rpath(tool), origin, "{tool:?}");
    }
}

#[test]
fn prefix_rpath_selects_loader_syntax() {
    assert_eq!(Bundle::prefix_rpath(true), "@executable_path/../lib");
    assert_eq!(Bundle::prefix_rpath(false), "$ORIGIN/../lib");
}

#[test]
fn a_tools_native_rpath_reaches_the_native_libs_dir() {
    let (_temp, root) = canonical_tempdir();
    let app = Bundle::macos(root.join("acacia.app/Contents"));
    let tree = Bundle::prefix(root.join("tree"));
    for bundle in [app, tree] {
        for tool in Tool::ALL {
            let executable_dir = bundle.tool(tool).parent().unwrap().to_path_buf();
            let rpath = bundle.native_rpath(tool);
            let relative = rpath.split_once('/').unwrap().1;
            let mut resolved = executable_dir;
            for part in relative.split('/') {
                match part {
                    ".." => assert!(resolved.pop()),
                    part => resolved.push(part),
                }
            }
            assert_eq!(resolved, bundle.native_libs_dir(), "{tool:?} in {bundle:?}");
        }
    }
}

#[test]
fn the_test_runtime_sits_beside_the_managed_assemblies() {
    let name = test_runtime_library_name();
    assert_eq!(name, format!("{DLL_PREFIX}acacia_runtime{DLL_SUFFIX}"));
    let app = Bundle::macos(PathBuf::from("/A/acacia.app/Contents"));
    assert_eq!(
        app.test_runtime_library(),
        Path::new("/A/acacia.app/Contents/lib/dotnet").join(&name)
    );
    assert_eq!(app.test_runtime_rpath(), "@loader_path/../../Frameworks");
    let tree = Bundle::prefix(PathBuf::from("/A/tree"));
    assert_eq!(tree.test_runtime_library(), Path::new("/A/tree/lib/dotnet").join(&name));
    let origin = if cfg!(target_vendor = "apple") {
        "@loader_path/.."
    } else {
        "$ORIGIN/.."
    };
    assert_eq!(tree.test_runtime_rpath(), origin);
}

#[test]
fn prefix_library_rpath_selects_loader_syntax() {
    assert_eq!(Bundle::prefix_library_rpath(true), "@loader_path/..");
    assert_eq!(Bundle::prefix_library_rpath(false), "$ORIGIN/..");
}

#[test]
fn the_test_runtime_rpath_reaches_the_native_libs_dir() {
    let (_temp, root) = canonical_tempdir();
    for bundle in [
        Bundle::macos(root.join("acacia.app/Contents")),
        Bundle::prefix(root.join("tree")),
    ] {
        let mut resolved = bundle.test_runtime_library().parent().unwrap().to_path_buf();
        for part in bundle.test_runtime_rpath().split_once('/').unwrap().1.split('/') {
            match part {
                ".." => assert!(resolved.pop()),
                part => resolved.push(part),
            }
        }
        assert_eq!(resolved, bundle.native_libs_dir(), "{bundle:?}");
    }
}

#[test]
fn host_layouts_use_host_executable_names() {
    let layouts = [
        InstallLayout::Bundle(Bundle::prefix(PathBuf::from("/A/tree"))),
        InstallLayout::Flat(PathBuf::from("/A/target/release")),
    ];
    for layout in layouts {
        for tool in Tool::ALL {
            assert_eq!(
                layout.tool(tool).file_name(),
                Some(OsStr::new(&tool.file_name())),
                "{tool:?} in {layout:?}"
            );
        }
    }
}

#[test]
fn flat_output_resolves_back_to_its_directory() {
    let (_temp, root) = canonical_tempdir();
    let layout = InstallLayout::Flat(root.join("target/release"));
    for tool in Tool::ALL {
        let executable = layout.tool(tool);
        write_file(&executable);
        assert_eq!(InstallLayout::of_executable(&executable), Some(layout.clone()));
    }
    assert_eq!(layout.bundle(), None);
}

#[test]
fn bundle_shapes_without_the_install_identity_are_flat() {
    let (_temp, root) = canonical_tempdir();
    let outer = Bundle::macos(root.join("acacia.app/Contents"));
    for executable in [
        root.join(".cargo/bin/acacia"),
        root.join("builds/release/bundle/acacia-editor.app/Contents/MacOS/acacia-editor"),
        outer.tool(Tool::Editor),
    ] {
        write_file(&executable);
        assert_eq!(
            InstallLayout::of_executable(&executable),
            Some(InstallLayout::Flat(executable.parent().unwrap().to_path_buf())),
            "{}",
            executable.display()
        );
    }
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    fn link(target: &Path, link: &Path) {
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(target, link).unwrap();
    }

    #[test]
    fn a_command_link_resolves_to_the_bundle_it_points_into() {
        let (_temp, root) = canonical_tempdir();
        let payload = Bundle::prefix(root.join("dev-bundles/a/payload"));
        install(&payload);
        let cli = payload.tool(Tool::Cli);
        write_file(&cli);
        let command = root.join("prefix/bin").join(Tool::Cli.file_name());
        link(&cli, &command);

        assert_eq!(
            InstallLayout::of_executable(&command),
            Some(InstallLayout::Bundle(payload))
        );
    }

    #[test]
    fn a_bundle_tool_linked_to_cargo_output_stays_in_the_bundle() {
        let (_temp, root) = canonical_tempdir();
        let bundle = Bundle::macos(root.join("acacia.app/Contents"));
        install(&bundle);
        let built = root.join("target/release/acacia");
        write_file(&built);
        link(&built, &bundle.tool(Tool::Cli));

        assert_eq!(
            InstallLayout::of_executable(&bundle.tool(Tool::Cli)),
            Some(InstallLayout::Bundle(bundle))
        );
    }

    #[test]
    fn a_linked_loose_tool_resolves_to_the_directory_it_points_into() {
        let (_temp, root) = canonical_tempdir();
        let built = root.join("target/release").join(Tool::Cli.file_name());
        write_file(&built);
        let command = root.join("elsewhere").join(Tool::Cli.file_name());
        link(&built, &command);

        assert_eq!(
            InstallLayout::of_executable(&command),
            Some(InstallLayout::Flat(root.join("target/release")))
        );
    }
}
