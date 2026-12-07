use super::*;

const LC_LOAD_DYLIB: u32 = 0x0c;
const LC_ID_DYLIB: u32 = 0x0d;
const LC_RPATH: u32 = 0x8000_001c;
const MH_EXECUTE: u32 = 2;
const MH_DYLIB: u32 = 6;

fn macho_command(kind: u32, string_offset: u32, string: &str, dylib: bool) -> Vec<u8> {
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

fn minimal_macho(filetype: u32, id: Option<&str>, deps: &[&str], rpaths: &[&str]) -> Vec<u8> {
    let mut commands = Vec::new();
    let mut count = 0u32;
    if let Some(id) = id {
        commands.extend(macho_command(LC_ID_DYLIB, 24, id, true));
        count += 1;
    }
    for dep in deps {
        commands.extend(macho_command(LC_LOAD_DYLIB, 24, dep, true));
        count += 1;
    }
    for rpath in rpaths {
        commands.extend(macho_command(LC_RPATH, 12, rpath, false));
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

fn write_file(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn licensed_prefix(root: &Path, name: &str) -> PathBuf {
    let prefix = root.join(name);
    fs::create_dir_all(prefix.join("lib")).unwrap();
    write_file(&prefix.join("share/licenses/SOURCES.txt"), b"sources\n");
    prefix
}

#[test]
fn only_prefixes_with_licenses_are_searched_for_libraries() {
    let temp = tempfile::tempdir().unwrap();
    let native = licensed_prefix(temp.path(), "native");
    let system = temp.path().join("system/lib");
    fs::create_dir_all(&system).unwrap();
    let path = env::join_paths([
        native.join("lib"),
        native.join("lib"),
        system,
        PathBuf::from("relative/lib"),
        temp.path().join("missing/lib"),
    ])
    .unwrap();

    assert_eq!(pinned_library_dirs(Some(&path)), vec![native.join("lib")]);
    assert!(pinned_library_dirs(None).is_empty());
}

#[test]
fn needed_libraries_skips_non_elf_and_rejects_oversized_or_truncated_elf() {
    let temp = tempfile::tempdir().unwrap();
    let search = temp.path().join("lib");
    fs::create_dir_all(&search).unwrap();

    let script = temp.path().join("script.sh");
    write_file(&script, b"#!/bin/sh\necho non-elf payload longer than sixteen bytes\n");
    assert!(
        needed_libraries(&[script], std::slice::from_ref(&search))
            .unwrap()
            .is_empty()
    );

    let short = temp.path().join("short");
    write_file(&short, b"short");
    assert!(
        needed_libraries(&[short], std::slice::from_ref(&search))
            .unwrap()
            .is_empty()
    );

    let truncated = temp.path().join("truncated.elf");
    let mut truncated_bytes = b"\x7fELF\x02\x01\x01\x00".to_vec();
    truncated_bytes.resize(24, 0);
    write_file(&truncated, &truncated_bytes);
    assert!(matches!(
        needed_libraries(&[truncated], std::slice::from_ref(&search)),
        Err(NativeLibraryError::Parse { .. })
    ));

    let oversized = temp.path().join("oversized.elf");
    let mut oversized_file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&oversized)
        .unwrap();
    oversized_file.write_all(&truncated_bytes).unwrap();
    oversized_file.set_len(MAX_BINARY_BYTES + 1).unwrap();
    assert!(matches!(
        needed_libraries(&[oversized], std::slice::from_ref(&search)),
        Err(NativeLibraryError::TooLarge { .. })
    ));
}

#[test]
fn needed_libraries_reads_macho_deps_ignores_os_libs_and_refuses_universal_binaries() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = licensed_prefix(temp.path(), "native");
    let lib_dir = prefix.join("lib");
    let inner = lib_dir.join("libinner.1.dylib");
    let outer = lib_dir.join("libouter.1.dylib");
    write_file(
        &inner,
        &minimal_macho(MH_DYLIB, Some("@rpath/libinner.1.dylib"), &[], &[]),
    );
    write_file(
        &outer,
        &minimal_macho(
            MH_DYLIB,
            Some("@rpath/libouter.1.dylib"),
            &["/usr/lib/libc++.1.dylib", "@loader_path/libinner.1.dylib"],
            &[],
        ),
    );
    let tool = temp.path().join("acacia");
    write_file(
        &tool,
        &minimal_macho(
            MH_EXECUTE,
            None,
            &[
                "/usr/lib/libSystem.B.dylib",
                "/System/Library/Frameworks/Metal.framework/Metal",
                "@rpath/libouter.1.dylib",
            ],
            &["@executable_path/../lib"],
        ),
    );

    let libs = needed_libraries(&[tool], std::slice::from_ref(&lib_dir)).unwrap();
    assert_eq!(
        libs,
        vec![
            NativeLibrary {
                source: inner.canonicalize().unwrap(),
                name: "libinner.1.dylib".to_owned(),
            },
            NativeLibrary {
                source: outer.canonicalize().unwrap(),
                name: "libouter.1.dylib".to_owned(),
            },
        ]
    );

    let fat = temp.path().join("universal");
    let mut fat_bytes = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 0];
    fat_bytes.resize(64, 0);
    write_file(&fat, &fat_bytes);
    assert!(matches!(
        needed_libraries(&[fat], &[lib_dir]),
        Err(NativeLibraryError::UniversalBinary { .. })
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn needed_libraries_collects_transitive_elf_deps_and_skips_os_libs() {
    use std::process::Command;

    let temp = tempfile::tempdir().unwrap();
    let prefix = licensed_prefix(temp.path(), "native");
    let lib_dir = prefix.join("lib");

    let inner_c = temp.path().join("inner.c");
    write_file(&inner_c, b"int acacia_native_inner(void) { return 7; }\n");
    let inner_so = lib_dir.join("libacacia_native_inner.so");
    assert!(
        Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,-soname,libacacia_native_inner.so"])
            .arg(&inner_c)
            .arg("-o")
            .arg(&inner_so)
            .status()
            .unwrap()
            .success()
    );

    let outer_c = temp.path().join("outer.c");
    write_file(
        &outer_c,
        b"int acacia_native_inner(void); int acacia_native_outer(void) { return acacia_native_inner(); }\n",
    );
    let outer_so = lib_dir.join("libacacia_native_outer.so");
    assert!(
        Command::new("cc")
            .args([
                "-shared",
                "-fPIC",
                "-Wl,-soname,libacacia_native_outer.so",
                "-Wl,--enable-new-dtags,-rpath,$ORIGIN",
            ])
            .arg(&outer_c)
            .arg("-L")
            .arg(&lib_dir)
            .arg("-lacacia_native_inner")
            .arg("-o")
            .arg(&outer_so)
            .status()
            .unwrap()
            .success()
    );

    let main_c = temp.path().join("main.c");
    write_file(
        &main_c,
        b"int acacia_native_outer(void); int main(void) { return acacia_native_outer() == 7 ? 0 : 1; }\n",
    );
    let exe = temp.path().join("tool");
    assert!(
        Command::new("cc")
            .arg(&main_c)
            .arg("-L")
            .arg(&lib_dir)
            .arg("-lacacia_native_outer")
            .arg("-o")
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );

    let libs = needed_libraries(&[exe], &[lib_dir]).unwrap();
    assert_eq!(
        libs,
        vec![
            NativeLibrary {
                source: inner_so.canonicalize().unwrap(),
                name: "libacacia_native_inner.so".to_owned(),
            },
            NativeLibrary {
                source: outer_so.canonicalize().unwrap(),
                name: "libacacia_native_outer.so".to_owned(),
            },
        ]
    );
}

#[test]
fn stage_libraries_is_idempotent_and_rejects_conflicts_and_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let lib_dir = temp.path().join("bundle/lib");
    stage_libraries(&[], &lib_dir).unwrap();
    assert!(!lib_dir.exists());

    let src_a = temp.path().join("src/liba.so");
    write_file(&src_a, b"library-a-bytes");
    let lib = NativeLibrary {
        source: src_a.clone(),
        name: "liba.so".to_owned(),
    };
    stage_libraries(std::slice::from_ref(&lib), &lib_dir).unwrap();
    assert_eq!(fs::read(lib_dir.join("liba.so")).unwrap(), b"library-a-bytes");

    stage_libraries(std::slice::from_ref(&lib), &lib_dir).unwrap();

    let src_other = temp.path().join("other/liba.so");
    write_file(&src_other, b"different-bytes");
    let differing = NativeLibrary {
        source: src_other,
        name: "liba.so".to_owned(),
    };
    assert!(matches!(
        stage_libraries(std::slice::from_ref(&differing), &lib_dir),
        Err(NativeLibraryError::DestinationContentDiffers { .. })
    ));
    assert!(matches!(
        stage_libraries(&[lib, differing], &lib_dir),
        Err(NativeLibraryError::Conflict { .. })
    ));

    #[cfg(unix)]
    {
        let target = temp.path().join("outside");
        write_file(&target, b"outside");
        let symlink_dest = lib_dir.join("libb.so");
        std::os::unix::fs::symlink(&target, &symlink_dest).unwrap();
        let src_b = temp.path().join("src/libb.so");
        write_file(&src_b, b"outside");
        assert!(matches!(
            stage_libraries(
                &[NativeLibrary {
                    source: src_b,
                    name: "libb.so".to_owned(),
                }],
                &lib_dir,
            ),
            Err(NativeLibraryError::DestinationSymlink { .. })
        ));
    }
}
