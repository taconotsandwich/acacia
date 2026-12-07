use super::*;
use crate::dev_bundle::native_libs::tests::{MH_DYLIB, MH_EXECUTE, macho, write};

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
    assert_eq!(expand("$ORIGIN/../lib", tool, tool), Some(PathBuf::from("/A/lib")));
    assert_eq!(expand("@loader_path", dir, tool), Some(PathBuf::from("/A/lib")));
    assert_eq!(
        expand("@executable_path/../lib", dir, tool),
        Some(PathBuf::from("/A/lib"))
    );
    assert_eq!(expand("/abs", dir, tool), None);
}

#[cfg(target_os = "linux")]
#[test]
fn an_elf_tool_may_load_only_the_system_and_what_the_bundle_holds() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    let exe = std::env::current_exe().unwrap();
    let needed = read_loads(&exe).unwrap().unwrap().needed;
    fs::create_dir_all(bundle.tool(Tool::Cli).parent().unwrap()).unwrap();
    fs::copy(&exe, bundle.tool(Tool::Cli)).unwrap();

    let found = problems(&bundle);

    let unknown: Vec<&String> = needed
        .iter()
        .filter(|name| !LINUX_OS_LIBRARIES.contains(&name.as_str()))
        .collect();
    assert_eq!(
        found
            .iter()
            .filter(|line| line.contains("neither in the bundle"))
            .count(),
        unknown.len()
    );
}

#[test]
fn linux_os_libraries_include_zlib_and_udev_for_bundled_tools_and_codecs() {
    for name in ["libz.so.1", "libudev.so.1", "libasound.so.2"] {
        assert!(LINUX_OS_LIBRARIES.contains(&name), "{name}");
    }
    assert!(!LINUX_OS_LIBRARIES.contains(&"libavcodec.so.63"));
}

fn minimal_elf64_with_needed(needed: &str) -> Vec<u8> {
    let strtab = [b"\0".as_slice(), needed.as_bytes(), b"\0".as_slice()].concat();
    let dyn_off = 64_usize + 56 * 2;
    let dyn_len = 16 * 4;
    let strtab_off = dyn_off + dyn_len;
    let total_len = strtab_off + strtab.len();
    let mut buf = vec![0_u8; total_len];

    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 2;
    buf[5] = 1;
    buf[6] = 1;
    buf[16..18].copy_from_slice(&3_u16.to_le_bytes());
    buf[18..20].copy_from_slice(&62_u16.to_le_bytes());
    buf[20..24].copy_from_slice(&1_u32.to_le_bytes());
    buf[32..40].copy_from_slice(&(64_u64).to_le_bytes());
    buf[52..54].copy_from_slice(&64_u16.to_le_bytes());
    buf[54..56].copy_from_slice(&56_u16.to_le_bytes());
    buf[56..58].copy_from_slice(&2_u16.to_le_bytes());

    let mut write_phdr = |off: usize, p_type: u32, p_flags: u32, offset: usize, size: usize, align: u64| {
        buf[off..off + 4].copy_from_slice(&p_type.to_le_bytes());
        buf[off + 4..off + 8].copy_from_slice(&p_flags.to_le_bytes());
        buf[off + 8..off + 16].copy_from_slice(&(offset as u64).to_le_bytes());
        buf[off + 16..off + 24].copy_from_slice(&(offset as u64).to_le_bytes());
        buf[off + 24..off + 32].copy_from_slice(&(offset as u64).to_le_bytes());
        buf[off + 32..off + 40].copy_from_slice(&(size as u64).to_le_bytes());
        buf[off + 40..off + 48].copy_from_slice(&(size as u64).to_le_bytes());
        buf[off + 48..off + 56].copy_from_slice(&align.to_le_bytes());
    };
    write_phdr(64, 1, 5, 0, total_len, 0x1000);
    write_phdr(64 + 56, 2, 6, dyn_off, dyn_len, 8);

    let entries = [
        (5_i64, strtab_off as u64),
        (10_i64, strtab.len() as u64),
        (1_i64, 1_u64),
        (0_i64, 0_u64),
    ];
    for (idx, (tag, val)) in entries.into_iter().enumerate() {
        let off = dyn_off + idx * 16;
        buf[off..off + 8].copy_from_slice(&tag.to_le_bytes());
        buf[off + 8..off + 16].copy_from_slice(&val.to_le_bytes());
    }
    buf[strtab_off..].copy_from_slice(&strtab);
    buf
}

#[test]
fn elf_tool_with_unbundled_dependency_is_reported() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    write(
        &bundle.tool(Tool::Cli),
        &minimal_elf64_with_needed("libunbundled_test.so.1"),
    );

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
