use super::*;

const LC_LOAD_DYLIB: u32 = 0x0c;
const LC_ID_DYLIB: u32 = 0x0d;
const LC_RPATH: u32 = 0x8000_001c;
pub(super) const MH_EXECUTE: u32 = 2;
pub(super) const MH_DYLIB: u32 = 6;

fn command(kind: u32, string_offset: u32, string: &str, dylib: bool) -> Vec<u8> {
    let mut body = string.as_bytes().to_vec();
    body.push(0);
    while !(string_offset as usize + body.len()).is_multiple_of(8) {
        body.push(0);
    }
    let mut out = Vec::new();
    out.extend(kind.to_le_bytes());
    out.extend((string_offset + body.len() as u32).to_le_bytes());
    out.extend(string_offset.to_le_bytes());
    if dylib {
        out.extend([0u8; 12]);
    }
    out.extend(body);
    out
}

/// A thin arm64 Mach-O image holding only the load commands the planner reads.
pub(super) fn macho(filetype: u32, id: Option<&str>, deps: &[&str], rpaths: &[&str]) -> Vec<u8> {
    let mut commands = Vec::new();
    let mut count = 0u32;
    if let Some(id) = id {
        commands.extend(command(LC_ID_DYLIB, 24, id, true));
        count += 1;
    }
    for dep in deps {
        commands.extend(command(LC_LOAD_DYLIB, 24, dep, true));
        count += 1;
    }
    for rpath in rpaths {
        commands.extend(command(LC_RPATH, 12, rpath, false));
        count += 1;
    }
    let mut out = Vec::new();
    out.extend(0xfeed_facfu32.to_le_bytes());
    out.extend(0x0100_000cu32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(filetype.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((commands.len() as u32).to_le_bytes());
    out.extend([0u8; 8]);
    out.extend(commands);
    out
}

/// A minimal 64-bit little-endian ELF image holding only the `DT_NEEDED`
/// entries `needed_libraries` and `check` read.
pub(super) fn elf64_with_needed(needed: &[&str]) -> Vec<u8> {
    let mut strtab = vec![0_u8];
    let mut offsets = Vec::with_capacity(needed.len());
    for name in needed {
        offsets.push(strtab.len() as u64);
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
    }
    let dyn_off = 64_usize + 56 * 2;
    let dyn_len = 16 * (3 + offsets.len());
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

    let mut entries = Vec::with_capacity(3 + offsets.len());
    entries.push((5_i64, strtab_off as u64));
    entries.push((10_i64, strtab.len() as u64));
    for offset in offsets {
        entries.push((1_i64, offset));
    }
    entries.push((0_i64, 0_u64));
    for (idx, (tag, val)) in entries.into_iter().enumerate() {
        let off = dyn_off + idx * 16;
        buf[off..off + 8].copy_from_slice(&tag.to_le_bytes());
        buf[off + 8..off + 16].copy_from_slice(&val.to_le_bytes());
    }
    buf[strtab_off..].copy_from_slice(&strtab);
    buf
}

pub(super) fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A native prefix holding `lib/` and the license folder that ships with it.
pub(super) fn prefix(root: &Path, name: &str) -> PathBuf {
    let prefix = root.join(name);
    fs::create_dir_all(prefix.join("lib")).unwrap();
    write(&prefix.join("share/licenses/SOURCES.txt"), b"sources\n");
    write(&prefix.join("share/licenses/ffmpeg/COPYING.LGPLv2.1"), b"lgpl\n");
    prefix
}

#[test]
fn every_vendored_dylib_is_named_by_rpath_and_loaded_through_the_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let avcodec = native.join("lib/libavcodec.62.dylib");
    let avutil = native.join("lib/libavutil.60.dylib");
    let (avcodec_name, avutil_name) = (avcodec.display().to_string(), avutil.display().to_string());
    write(
        &avcodec,
        &macho(
            MH_DYLIB,
            Some(&avcodec_name),
            &["/usr/lib/libc++.1.dylib", &avutil_name],
            &[],
        ),
    );
    write(
        &avutil,
        &macho(MH_DYLIB, Some(&avutil_name), &["/usr/lib/libSystem.B.dylib"], &[]),
    );
    let tool = temp.path().join("copy/acacia");
    write(
        &tool,
        &macho(
            MH_EXECUTE,
            None,
            &["/usr/lib/libSystem.B.dylib", &avcodec_name],
            &["/work/local/ffmpeg/lib"],
        ),
    );
    let libs_dir = temp.path().join("copy/Frameworks");

    let plan = plan_macho(
        &[(tool.clone(), "@executable_path/../Frameworks".to_string())],
        &libs_dir,
    )
    .unwrap();

    assert_eq!(
        plan.libs,
        vec![
            NativeLibrary {
                source: avcodec.clone(),
                name: "libavcodec.62.dylib".to_string()
            },
            NativeLibrary {
                source: avutil.clone(),
                name: "libavutil.60.dylib".to_string()
            },
        ]
    );
    let mut edits: Vec<Vec<String>> = plan.edits.iter().map(MachoEdit::tool_args).collect();
    edits.sort();
    let strings = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
    let mut expected = vec![
        strings(&[
            "-change",
            &avcodec_name,
            "@rpath/libavcodec.62.dylib",
            "-delete_rpath",
            "/work/local/ffmpeg/lib",
            "-add_rpath",
            "@executable_path/../Frameworks",
            &tool.display().to_string(),
        ]),
        strings(&[
            "-id",
            "@rpath/libavcodec.62.dylib",
            "-change",
            &avutil_name,
            "@rpath/libavutil.60.dylib",
            "-add_rpath",
            "@loader_path",
            &libs_dir.join("libavcodec.62.dylib").display().to_string(),
        ]),
        strings(&[
            "-id",
            "@rpath/libavutil.60.dylib",
            &libs_dir.join("libavutil.60.dylib").display().to_string(),
        ]),
    ];
    expected.sort();
    assert_eq!(edits, expected);
}

#[test]
fn a_tool_that_loads_only_system_libraries_is_left_alone() {
    let temp = tempfile::tempdir().unwrap();
    let tool = temp.path().join("acacia");
    write(
        &tool,
        &macho(
            MH_EXECUTE,
            None,
            &[
                "/usr/lib/libSystem.B.dylib",
                "/System/Library/Frameworks/Metal.framework/Metal",
            ],
            &[],
        ),
    );

    let plan = plan_macho(&[(tool, "@executable_path/../Frameworks".to_string())], temp.path()).unwrap();

    assert!(plan.libs.is_empty());
    assert!(plan.edits.is_empty());
}

#[test]
fn a_dependency_with_no_fixed_place_or_no_file_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let tool = temp.path().join("acacia");
    let rpath = "@executable_path/../Frameworks".to_string();

    write(&tool, &macho(MH_EXECUTE, None, &["@rpath/libavcodec.62.dylib"], &[]));
    let error = plan_macho(&[(tool.clone(), rpath.clone())], temp.path()).unwrap_err();
    assert!(
        matches!(
            error,
            NativeLibsError::UnfixedMachoDependency {
                ref loader,
                ref dependency,
            } if *loader == tool && dependency == "@rpath/libavcodec.62.dylib"
        ),
        "{error}"
    );

    write(&tool, &macho(MH_EXECUTE, None, &["/nowhere/libavcodec.62.dylib"], &[]));
    let error = plan_macho(&[(tool.clone(), rpath)], temp.path()).unwrap_err();
    assert!(
        matches!(
            error,
            NativeLibsError::MissingMachoDependency {
                ref loader,
                ref dependency,
            } if *loader == tool && dependency == "/nowhere/libavcodec.62.dylib"
        ),
        "{error}"
    );
}

#[test]
fn two_dylibs_with_one_file_name_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("one/libz.1.dylib");
    let second = temp.path().join("two/libz.1.dylib");
    write(&first, &macho(MH_DYLIB, None, &[], &[]));
    write(&second, &macho(MH_DYLIB, None, &[], &[]));
    let tool = temp.path().join("acacia");
    write(
        &tool,
        &macho(
            MH_EXECUTE,
            None,
            &[&first.display().to_string(), &second.display().to_string()],
            &[],
        ),
    );

    let error = plan_macho(&[(tool, "@loader_path".to_string())], temp.path()).unwrap_err();

    assert!(
        matches!(
            error,
            NativeLibsError::DuplicateDylibName {
                ref name,
                first: ref got_first,
                second: ref got_second,
            } if name == "libz.1.dylib" && *got_first == first && *got_second == second
        ),
        "{error}"
    );
}

#[test]
fn a_universal_binary_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let tool = temp.path().join("acacia");
    let mut fat = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 0];
    fat.resize(64, 0);
    write(&tool, &fat);

    let error = macho::read_macho(&tool).unwrap_err();

    assert!(
        matches!(
            error,
            NativeLibsError::UniversalBinary { ref path } | NativeLibsError::ParseBinary { ref path, .. }
                if *path == tool
        ),
        "{error}"
    );
}

fn staged_app(root: &Path, native: &Path) -> (Bundle, PathBuf) {
    let bundle = Bundle::macos(root.join("copy/acacia.app/Contents"));
    let avutil = native.join("lib/libavutil.60.dylib").display().to_string();
    write(
        &native.join("lib/libavutil.60.dylib"),
        &macho(MH_DYLIB, Some(&avutil), &[], &[]),
    );
    write(
        &bundle.tool(Tool::Cli),
        &macho(MH_EXECUTE, None, &["/usr/lib/libSystem.B.dylib", &avutil], &[]),
    );
    write(
        &bundle.tool(Tool::Launcher),
        &macho(MH_EXECUTE, None, &["/usr/lib/libSystem.B.dylib"], &[]),
    );
    write(&bundle.tool(Tool::Editor), &macho(MH_EXECUTE, None, &[&avutil], &[]));
    (bundle, native.join("lib/libavutil.60.dylib"))
}

#[test]
fn a_macos_copy_takes_the_libraries_and_licenses_and_each_tool_is_rewritten() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let (bundle, avutil) = staged_app(temp.path(), &native);
    let mut rewritten = Vec::new();

    finish_native_libs_with(&bundle, &[], |edit| {
        rewritten.push(edit.file.clone());
        Ok(())
    })
    .unwrap();

    assert_eq!(
        fs::read(bundle.native_libs_dir().join("libavutil.60.dylib")).unwrap(),
        fs::read(&avutil).unwrap()
    );
    let licenses = bundle.resources_dir().join("licenses/native");
    assert_eq!(fs::read(licenses.join("SOURCES.txt")).unwrap(), b"sources\n");
    assert_eq!(fs::read(licenses.join("ffmpeg/COPYING.LGPLv2.1")).unwrap(), b"lgpl\n");
    rewritten.sort();
    let mut expected = vec![
        bundle.tool(Tool::Cli),
        bundle.tool(Tool::Editor),
        bundle.native_libs_dir().join("libavutil.60.dylib"),
    ];
    expected.sort();
    assert_eq!(rewritten, expected);
}

#[test]
fn a_macos_copy_points_the_test_runtime_at_the_libraries_it_loads() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let (bundle, avutil) = staged_app(temp.path(), &native);
    let avutil = avutil.display().to_string();
    write(
        &bundle.test_runtime_library(),
        &macho(MH_DYLIB, Some("@rpath/libacacia_runtime.dylib"), &[&avutil], &[]),
    );
    let mut rewritten = Vec::new();

    finish_native_libs_with(&bundle, &[], |edit| {
        rewritten.push(edit.tool_args());
        Ok(())
    })
    .unwrap();

    let test_runtime = bundle.test_runtime_library().display().to_string();
    let edit = rewritten
        .iter()
        .find(|args| args.last() == Some(&test_runtime))
        .expect("the test runtime is rewritten");
    assert_eq!(
        *edit,
        [
            "-change",
            avutil.as_str(),
            "@rpath/libavutil.60.dylib",
            "-add_rpath",
            "@loader_path/../../Frameworks",
            test_runtime.as_str(),
        ]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_linux_copy_takes_the_shared_objects_the_test_runtime_loads() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let held = "libacacia_fixture.so.1";
    write(&native.join("lib").join(held), &elf64_with_needed(&["libc.so.6"]));
    let bundle = Bundle::prefix(temp.path().join("copy/tree"));
    write(&bundle.tool(Tool::Cli), &elf64_with_needed(&["libc.so.6"]));
    write(&bundle.test_runtime_library(), &elf64_with_needed(&[held, "libc.so.6"]));

    finish_native_libs_with(&bundle, &[native.join("lib")], |_| {
        panic!("an ELF library is never edited")
    })
    .unwrap();

    assert!(bundle.native_libs_dir().join(held).is_file());
    assert!(bundle.resources_dir().join("licenses/native/SOURCES.txt").is_file());
}

#[test]
fn a_library_without_its_licenses_is_not_bundled() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let (bundle, _) = staged_app(temp.path(), &native);
    fs::remove_dir_all(native.join("share")).unwrap();

    let error = finish_native_libs_with(&bundle, &[], |_| Ok(())).unwrap_err();

    assert!(
        matches!(
            error,
            NativeLibsError::MissingLicensesDir { ref library }
                if *library == native.join("lib/libavutil.60.dylib")
        ),
        "{error}"
    );
    assert!(!bundle.native_libs_dir().exists());
}

#[test]
fn libraries_from_two_prefixes_are_not_bundled() {
    let temp = tempfile::tempdir().unwrap();
    let first = prefix(temp.path(), "first");
    let second = prefix(temp.path(), "second");
    let libs = [
        NativeLibrary {
            source: first.join("lib/liba.so.1"),
            name: "liba.so.1".to_string(),
        },
        NativeLibrary {
            source: second.join("lib/libb.so.1"),
            name: "libb.so.1".to_string(),
        },
    ];

    let error = native_licenses(&libs).unwrap_err();

    assert!(
        matches!(error, NativeLibsError::MultiplePrefixes { count: 2 }),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_linked_tool_is_never_edited_in_place() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let (bundle, _) = staged_app(temp.path(), &native);
    let built = temp.path().join("target/acacia");
    write(&built, &macho(MH_EXECUTE, None, &[], &[]));
    fs::remove_file(bundle.tool(Tool::Cli)).unwrap();
    std::os::unix::fs::symlink(&built, bundle.tool(Tool::Cli)).unwrap();

    let error = finish_native_libs_with(&bundle, &[], |_| Ok(())).unwrap_err();

    assert!(
        matches!(error, NativeLibsError::ToolIsSymlink { ref path } if *path == bundle.tool(Tool::Cli)),
        "{error}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_linux_copy_takes_the_shared_objects_the_prefix_holds_and_leaves_the_rest() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let held = "libacacia_fixture.so.1";
    let transitive = "libacacia_fixture_dep.so.1";
    let system = ["libc.so.6", "libm.so.6"];
    write(
        &native.join("lib").join(held),
        &elf64_with_needed(&[transitive, "libc.so.6"]),
    );
    write(&native.join("lib").join(transitive), &elf64_with_needed(&["libc.so.6"]));
    let bundle = Bundle::prefix(temp.path().join("copy/tree"));
    write(
        &bundle.tool(Tool::Cli),
        &elf64_with_needed(&[held, system[0], system[1]]),
    );

    finish_native_libs_with(&bundle, &[native.join("lib")], |_| {
        panic!("an ELF tool is never edited")
    })
    .unwrap();

    assert!(bundle.native_libs_dir().join(held).is_file());
    assert!(bundle.native_libs_dir().join(transitive).is_file());
    for name in system {
        assert!(!bundle.native_libs_dir().join(name).exists(), "{name}");
    }
    assert!(bundle.resources_dir().join("licenses/native/SOURCES.txt").is_file());
}

#[test]
fn a_bundle_that_loads_nothing_from_the_prefix_is_left_as_it_is() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = Bundle::prefix(temp.path().join("tree"));
    write(&bundle.tool(Tool::Cli), b"#!/bin/sh\n");

    finish_native_libs_with(&bundle, &[], |_| panic!("nothing to edit")).unwrap();

    assert!(!bundle.native_libs_dir().exists());
    assert!(!bundle.resources_dir().exists());
}

#[cfg(unix)]
#[test]
fn finish_native_libs_rejects_a_symlinked_tool() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let (bundle, _) = staged_app(temp.path(), &native);
    let built = temp.path().join("target/acacia");
    write(&built, &macho(MH_EXECUTE, None, &[], &[]));
    fs::remove_file(bundle.tool(Tool::Cli)).unwrap();
    std::os::unix::fs::symlink(&built, bundle.tool(Tool::Cli)).unwrap();

    let error = finish_native_libs(temp.path(), &bundle).unwrap_err();

    assert!(
        matches!(error, NativeLibsError::ToolIsSymlink { ref path } if *path == bundle.tool(Tool::Cli)),
        "{error}"
    );
}

#[test]
fn rewrite_macho_fails_on_missing_tool_or_target() {
    let temp = tempfile::tempdir().unwrap();
    let native = prefix(temp.path(), "native");
    let (bundle, _) = staged_app(temp.path(), &native);
    let plan = macho::plan_macho(
        &[(bundle.tool(Tool::Cli), "@executable_path/../Frameworks".to_owned())],
        &bundle.native_libs_dir(),
    )
    .unwrap();
    fs::remove_file(&plan.edits[0].file).unwrap();

    assert!(rewrite_macho(temp.path(), &plan.edits[0]).is_err());
}
