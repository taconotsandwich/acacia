use super::*;
use crate::dev_bundle::native_libs::tests::{MH_DYLIB, MH_EXECUTE, elf64_with_needed, macho, write};

fn app(root: &Path) -> Bundle {
    Bundle::macos(root.join("acacia.app/Contents"))
}

fn licensed(bundle: &Bundle, archive: &str) {
    let folder = bundle.resources_dir().join("licenses/native");
    write(&folder.join("SOURCES.txt"), format!("archive: {archive}\n").as_bytes());
    write(&folder.join(archive), b"source");
}

fn bundled_dylib(bundle: &Bundle) {
    write(
        &bundle.native_libs_dir().join("libavutil.60.dylib"),
        &macho(
            MH_DYLIB,
            Some("@rpath/libavutil.60.dylib"),
            &["/usr/lib/libSystem.B.dylib"],
            &[],
        ),
    );
}

fn problems(bundle: &Bundle) -> Vec<String> {
    native_lib_problems(bundle).unwrap()
}

#[test]
fn a_bundle_that_loads_only_itself_and_the_system_has_no_problems() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    bundled_dylib(&bundle);
    licensed(&bundle, "ffmpeg-9.0.2.tar.xz");
    write(
        &bundle.tool(Tool::Cli),
        &macho(
            MH_EXECUTE,
            None,
            &["/usr/lib/libSystem.B.dylib", "@rpath/libavutil.60.dylib"],
            &["@executable_path/../Frameworks"],
        ),
    );
    write(
        &bundle.tool(Tool::Editor),
        &macho(
            MH_EXECUTE,
            None,
            &["@rpath/libavutil.60.dylib"],
            &["@executable_path/../../../../../Frameworks"],
        ),
    );

    assert_eq!(problems(&bundle), Vec::<String>::new());
}

#[test]
fn an_absolute_dependency_or_run_path_is_a_problem() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    write(
        &bundle.tool(Tool::Cli),
        &macho(
            MH_EXECUTE,
            None,
            &["/work/local/ffmpeg/lib/libavutil.60.dylib"],
            &["/work/local/ffmpeg/lib", "@executable_path/../../../outside"],
        ),
    );

    let found = problems(&bundle);

    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].contains("run path /work/local/ffmpeg/lib") && found[0].contains("not relative"));
    assert!(found[1].contains("leaves the bundle"));
    assert!(found[2].contains("libavutil.60.dylib") && found[2].contains("neither in the bundle"));
}

#[test]
fn a_dependency_the_bundle_does_not_hold_is_a_problem() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    write(
        &bundle.tool(Tool::Cli),
        &macho(
            MH_EXECUTE,
            None,
            &["@rpath/libavutil.60.dylib"],
            &["@executable_path/../Frameworks"],
        ),
    );

    let found = problems(&bundle);

    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("neither in the bundle"));
}

#[test]
fn a_bundled_dylib_must_carry_its_rpath_install_name() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    write(
        &bundle.native_libs_dir().join("libavutil.60.dylib"),
        &macho(MH_DYLIB, Some("/work/local/lib/libavutil.60.dylib"), &[], &[]),
    );
    licensed(&bundle, "a.tar");

    let found = problems(&bundle);

    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("not @rpath/libavutil.60.dylib"));
}

#[test]
fn the_play_child_loads_no_bundled_library() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    bundled_dylib(&bundle);
    licensed(&bundle, "a.tar");
    write(
        &bundle.tool(Tool::PlayChild),
        &macho(
            MH_EXECUTE,
            None,
            &["@rpath/libavutil.60.dylib"],
            &["@executable_path/../../../../../Frameworks"],
        ),
    );

    let found = problems(&bundle);

    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("play child"));
}

#[test]
fn bundled_libraries_need_their_license_folder_and_every_named_archive() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    bundled_dylib(&bundle);

    assert!(problems(&bundle)[0].contains("SOURCES.txt is missing"));

    write(
        &bundle.resources_dir().join("licenses/native/SOURCES.txt"),
        b"no archives\n",
    );
    assert!(problems(&bundle)[0].contains("names no source archive"));

    write(
        &bundle.resources_dir().join("licenses/native/SOURCES.txt"),
        b"archive: x.tar.xz\n",
    );
    assert!(problems(&bundle)[0].contains("source archive x.tar.xz is missing"));
}

#[test]
fn run_paths_resolve_against_the_loading_file_or_the_tool() {
    let dir = Path::new("/A/lib");
    let tool = Path::new("/A/bin");
    assert_eq!(
        expand("$ORIGIN/../lib", tool, Some(tool)),
        Some(PathBuf::from("/A/lib"))
    );
    assert_eq!(expand("@loader_path", dir, Some(tool)), Some(PathBuf::from("/A/lib")));
    assert_eq!(
        expand("@executable_path/../lib", dir, Some(tool)),
        Some(PathBuf::from("/A/lib"))
    );
    assert_eq!(expand("/abs", dir, Some(tool)), None);
    assert_eq!(expand("@executable_path/../lib", dir, None), None);
    assert_eq!(expand("@loader_path/..", dir, None), Some(PathBuf::from("/A")));
}

#[test]
fn the_test_runtime_loads_the_bundled_libraries_from_where_it_sits() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    bundled_dylib(&bundle);
    licensed(&bundle, "ffmpeg-9.0.2.tar.xz");
    write(
        &bundle.test_runtime_library(),
        &macho(
            MH_DYLIB,
            Some("@rpath/libacacia_runtime.dylib"),
            &["/usr/lib/libSystem.B.dylib", "@rpath/libavutil.60.dylib"],
            &[bundle.test_runtime_rpath()],
        ),
    );

    assert_eq!(problems(&bundle), Vec::<String>::new());
}

#[test]
fn the_test_runtime_may_not_name_the_executable_or_load_what_the_bundle_lacks() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    write(
        &bundle.test_runtime_library(),
        &macho(
            MH_DYLIB,
            Some("/opt/build/libacacia_runtime.dylib"),
            &["@rpath/libavutil.60.dylib"],
            &["@executable_path/../Frameworks"],
        ),
    );

    let found = problems(&bundle);

    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found[0].contains("run path @executable_path/../Frameworks, which is not relative to the bundle"),
        "{found:?}"
    );
    assert!(found[1].contains("loads @rpath/libavutil.60.dylib"), "{found:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn an_elf_tool_may_load_only_the_system_and_what_the_bundle_holds() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    write(
        &bundle.tool(Tool::Cli),
        &elf64_with_needed(&["libc.so.6", "libm.so.6", "libunbundled_fixture.so.1"]),
    );

    let found = problems(&bundle);

    let unbundled: Vec<&String> = found
        .iter()
        .filter(|line| line.contains("neither in the bundle"))
        .collect();
    assert_eq!(unbundled.len(), 1, "{found:?}");
    assert!(unbundled[0].contains("libunbundled_fixture.so.1"), "{found:?}");
}

#[test]
fn linux_os_libraries_include_zlib_and_udev_for_bundled_tools_and_codecs() {
    for name in ["libz.so.1", "libudev.so.1", "libasound.so.2"] {
        assert!(LINUX_OS_LIBRARIES.contains(&name), "{name}");
    }
    assert!(!LINUX_OS_LIBRARIES.contains(&"libavcodec.so.63"));
}

#[test]
fn elf_tool_with_unbundled_dependency_is_reported() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    write(&bundle.tool(Tool::Cli), &elf64_with_needed(&["libunbundled_test.so.1"]));

    let found = problems(&bundle);

    assert!(
        found.iter().any(|line| line.contains("libunbundled_test.so.1")),
        "{found:?}"
    );
}

#[test]
fn empty_native_libs_directory_requires_no_license_archives() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = app(temp.path());
    fs::create_dir_all(bundle.native_libs_dir()).unwrap();

    assert_eq!(problems(&bundle), Vec::<String>::new());
}

#[test]
fn managed_assemblies_beside_the_native_libraries_need_no_license_folder() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    write(&bundle.dotnet_dir().join("Acacia.Engine.dll"), b"managed");

    assert_eq!(problems(&bundle), Vec::<String>::new());
}
