use super::*;

#[test]
fn runtime_name_policy_rejects_private_libraries_and_path_aliases() {
    for (platform, accepted, rejected) in [
        (Platform::Elf, "libc.so.6", "libprivate.so"),
        (
            Platform::MachO {
                system_frameworks: false,
            },
            "/usr/lib/libSystem.B.dylib",
            "@loader_path/libprivate.dylib",
        ),
        (Platform::Pe, "KERNEL32.DLL", "private.dll"),
    ] {
        assert!(allowed_dependency(platform, accepted));
        assert!(!allowed_dependency(platform, rejected));
        assert!(!allowed_dependency(platform, &format!("sub/../{accepted}")));
    }
    assert!(!allowed_dependency(Platform::Elf, "/tmp/libc.so.6"));
    assert!(!allowed_dependency(
        Platform::MachO {
            system_frameworks: false,
        },
        "/usr/lib/../local/lib/private.dylib"
    ));
    assert!(!allowed_dependency(Platform::Pe, "C:\\private\\kernel32.dll"));
}

#[test]
fn malformed_and_universal_images_fail_closed() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("importer");
    std::fs::write(&path, b"invalid importer").unwrap();
    assert!(matches!(
        validate_importer_dependencies(&path),
        Err(ImporterDependencyError::InvalidImage { .. })
    ));
    std::fs::write(&path, [0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    assert!(matches!(
        validate_importer_dependencies(&path),
        Err(ImporterDependencyError::UnsupportedFormat { .. })
    ));
}

#[test]
fn pe_checks_ordinary_and_delay_imports_in_both_word_sizes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("importer.dll");
    for is_64 in [false, true] {
        for delayed in [false, true] {
            std::fs::write(&path, pe_image(is_64, delayed, "kernel32.dll")).unwrap();
            validate_importer_dependencies(&path).unwrap();
            std::fs::write(&path, pe_image(is_64, delayed, "private.dll")).unwrap();
            assert_private_dependency(&path, "private.dll");
        }
    }
}

#[test]
fn pe_accepts_the_system_synchronization_contract_without_trusting_api_set_prefixes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("importer.dll");
    for is_64 in [false, true] {
        for delayed in [false, true] {
            std::fs::write(&path, pe_image(is_64, delayed, "API-MS-WIN-CORE-SYNCH-L1-2-0.DLL")).unwrap();
            validate_importer_dependencies(&path).unwrap();
            for rejected in [
                "api-ms-win-core-synch-l9-9-9.dll",
                "api-ms-win-core-private-l1-2-0.dll",
                "private/api-ms-win-core-synch-l1-2-0.dll",
            ] {
                std::fs::write(&path, pe_image(is_64, delayed, rejected)).unwrap();
                assert_private_dependency(&path, rejected);
            }
        }
    }
}

#[test]
fn pe_rejects_forwarded_exports_without_import_descriptors() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("importer.dll");
    for is_64 in [false, true] {
        for target in ["private_helper.manifest", "private_helper.#1", "kernel32.GetLastError"] {
            std::fs::write(&path, pe_forwarded_image(is_64, target)).unwrap();
            let error = validate_importer_dependencies(&path).unwrap_err();
            assert!(
                matches!(
                    &error,
                    ImporterDependencyError::UnsupportedForwardedExport {
                        path: actual_path,
                        dependency,
                    } if actual_path == &path && dependency == target.split('.').next().unwrap()
                ),
                "{error}"
            );
            assert!(error.to_string().contains("statically link"));
        }
    }
}

#[test]
fn macho_checks_dependencies_and_embedded_search_paths() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("importer.dylib");
    for is_64 in [false, true] {
        std::fs::write(
            &path,
            macho_image(is_64, macho::LC_LOAD_DYLIB, "/usr/lib/libSystem.B.dylib"),
        )
        .unwrap();
        validate_importer_dependencies(&path).unwrap();
        std::fs::write(
            &path,
            macho_image(is_64, macho::LC_LOAD_DYLIB, "@loader_path/libprivate.dylib"),
        )
        .unwrap();
        assert_private_dependency(&path, "@loader_path/libprivate.dylib");
        std::fs::write(&path, macho_image(is_64, macho::LC_RPATH, "@loader_path")).unwrap();
        assert!(
            matches!(validate_importer_dependencies(&path), Err(ImporterDependencyError::UnsupportedSearchPath { search_path, .. }) if search_path == "@loader_path")
        );
    }
}

#[test]
fn only_an_editor_plugin_may_link_a_system_framework() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plugin.dylib");
    let metal = "/System/Library/Frameworks/Metal.framework/Versions/A/Metal";
    std::fs::write(&path, macho_image(true, macho::LC_LOAD_DYLIB, metal)).unwrap();
    validate_editor_plugin_dependencies(&path).unwrap();
    assert_private_dependency(&path, metal);
    let disallowed = "@rpath/Metal.framework/Metal";
    std::fs::write(&path, macho_image(true, macho::LC_LOAD_DYLIB, disallowed)).unwrap();
    assert!(matches!(
        validate_editor_plugin_dependencies(&path),
        Err(ImporterDependencyError::UnsupportedDependency { dependency, .. }) if dependency == disallowed
    ));

    let frameworks = Platform::MachO {
        system_frameworks: true,
    };
    assert!(allowed_dependency(frameworks, "/usr/lib/libSystem.B.dylib"));
    for rejected in [
        "/System/Library/PrivateFrameworks/SkyLight.framework/Versions/A/SkyLight",
        "/System/Library/Frameworks/Metal.framework/../../../../usr/local/lib/libprivate.dylib",
        "/System/Library/Frameworks/.framework/Metal",
        "/Library/Frameworks/Third.framework/Third",
        "@rpath/Metal.framework/Metal",
    ] {
        assert!(!allowed_dependency(frameworks, rejected), "{rejected}");
    }
}

#[test]
fn macho_accepts_legacy_library_and_loader_environment_commands() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("importer.dylib");
    for is_64 in [false, true] {
        for (command, name) in [
            (macho::LC_LOADFVMLIB, "/usr/lib/libfvm.dylib"),
            (macho::LC_PREBOUND_DYLIB, "/usr/lib/libprebound.dylib"),
            (macho::LC_DYLD_ENVIRONMENT, "DYLD_LIBRARY_PATH=@loader_path/private"),
        ] {
            std::fs::write(&path, macho_image(is_64, command, name)).unwrap();
            validate_importer_dependencies(&path).unwrap();
        }
    }
}

fn assert_private_dependency(path: &Path, expected: &str) {
    let error = validate_importer_dependencies(path).unwrap_err();
    assert!(
        matches!(
            &error,
            ImporterDependencyError::UnsupportedDependency {
                path: actual_path,
                dependency,
            } if actual_path == path && dependency == expected
        ),
        "{error}"
    );
    assert!(error.to_string().contains("statically link"));
}

#[cfg(all(target_os = "linux", feature = "loader"))]
#[test]
fn sibling_dependency_is_rejected_when_present_changed_or_missing() {
    let directory = tempfile::tempdir().unwrap();
    let helper_source = directory.path().join("helper.c");
    let helper = directory.path().join("libacacia_private_helper.so");
    std::fs::write(&helper_source, "int acacia_helper(void) { return 42; }\n").unwrap();
    compile_shared(&helper_source, &helper, &[]);
    let source = directory.path().join("importer.c");
    let importer = directory.path().join("importer.so");
    std::fs::write(
        &source,
        "extern int acacia_helper(void);\nint importer_probe(void) { return acacia_helper(); }\n",
    )
    .unwrap();
    compile_shared(
        &source,
        &importer,
        &[
            "-L",
            directory.path().to_str().unwrap(),
            "-lacacia_private_helper",
            "-Wl,-rpath,$ORIGIN",
        ],
    );
    {
        // SAFETY: `importer` is the plain C shared object compiled above, with no user
        // constructors, and its `$ORIGIN` helper has none either, so loading it runs no user
        // initializer code.
        let library = unsafe { libloading::Library::new(&importer) }.unwrap();
        let probe =
            // SAFETY: `importer_probe` is defined above as `int importer_probe(void)`, which is
            // exactly `unsafe extern "C" fn() -> i32` on this target; the `Symbol` borrows
            // `library`, which lives to the end of this block.
            unsafe { library.get::<unsafe extern "C" fn() -> i32>(b"importer_probe\0") }.unwrap();
        // SAFETY: `probe` was resolved with its exact C signature, takes no arguments, and only
        // returns `acacia_helper()`, which is `42` from the helper loaded through `$ORIGIN`;
        // `library` keeps both images mapped for the call.
        assert_eq!(unsafe { probe() }, 42);
    }
    assert_private_dependency(&importer, "libacacia_private_helper.so");
    #[cfg(feature = "native-importer")]
    {
        let digest = acacia_asset::hash_file(&importer).unwrap();
        // SAFETY: `importer` is the plain C shared object compiled above, with no user
        // constructors, and the dependency check refuses it before it is mapped.
        let error = unsafe { crate::FunctionRegistry::new().load_verified(&importer, &digest) }.unwrap_err();
        assert!(matches!(
            error,
            crate::DylibError::ImporterDependencies(ImporterDependencyError::UnsupportedDependency { .. })
        ));
    }
    std::fs::write(&helper_source, "int acacia_helper(void) { return 99; }\n").unwrap();
    compile_shared(&helper_source, &helper, &[]);
    assert_private_dependency(&importer, "libacacia_private_helper.so");
    std::fs::remove_file(&helper).unwrap();
    assert_private_dependency(&importer, "libacacia_private_helper.so");

    // Dynamic dependencies live in program headers even without sections.
    let mut bytes = std::fs::read(&importer).unwrap();
    if bytes[4] == 2 {
        bytes[40..48].fill(0);
        bytes[60..64].fill(0);
    } else {
        bytes[32..36].fill(0);
        bytes[48..52].fill(0);
    }
    std::fs::write(&importer, bytes).unwrap();
    assert_private_dependency(&importer, "libacacia_private_helper.so");
}

#[cfg(all(target_os = "linux", feature = "loader"))]
#[test]
fn elf_filter_and_auxiliary_dependencies_obey_the_same_runtime_contract() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("importer.c");
    let importer = directory.path().join("importer.so");
    std::fs::write(&source, "int importer_probe(void) { return 42; }\n").unwrap();
    for option in ["--filter", "--auxiliary"] {
        let flag = format!("-Wl,{option}=libacacia_private_helper.so");
        compile_shared(&source, &importer, &[&flag]);
        assert_private_dependency(&importer, "libacacia_private_helper.so");
    }
}

#[cfg(all(target_os = "linux", feature = "loader"))]
#[test]
fn self_contained_image_loads_from_snapshot_but_search_paths_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("importer.c");
    let importer = directory.path().join("importer.so");
    std::fs::write(&source, "int importer_probe(void) { return 42; }\n").unwrap();
    compile_shared(&source, &importer, &[]);
    validate_importer_dependencies(&importer).unwrap();
    let snapshot = tempfile::tempdir().unwrap();
    let copied = snapshot.path().join("importer.so");
    std::fs::copy(&importer, &copied).unwrap();
    validate_importer_dependencies(&copied).unwrap();
    // SAFETY: `copied` is a byte copy of the plain C shared object compiled above, which has no
    // user constructors and no dependencies, so loading it runs no user initializer code.
    let library = unsafe { libloading::Library::new(&copied) }.unwrap();
    let probe =
        // SAFETY: The C source above defines `int importer_probe(void)`, matching the requested
        // `unsafe extern "C" fn() -> i32`; `probe` borrows `library` and its last use is before
        // `drop(library)` below.
        unsafe { library.get::<unsafe extern "C" fn() -> i32>(b"importer_probe\0") }.unwrap();
    // SAFETY: `probe` has its exact C signature, takes no arguments, and returns the constant `42`;
    // `library` is still loaded here, since it is dropped only on the next line.
    assert_eq!(unsafe { probe() }, 42);
    drop(library);
    compile_shared(&source, &importer, &["-Wl,-rpath,$ORIGIN"]);
    assert!(
        matches!(validate_importer_dependencies(&importer), Err(ImporterDependencyError::UnsupportedSearchPath { search_path, .. }) if search_path == "$ORIGIN")
    );
}

#[cfg(all(target_os = "linux", feature = "loader"))]
fn compile_shared(source: &Path, output: &Path, arguments: &[&str]) {
    let result = std::process::Command::new("cc")
        .args(["-shared", "-fPIC"])
        .arg(source)
        .args(arguments)
        .arg("-o")
        .arg(output)
        .output()
        .expect("Linux importer dependency tests require cc");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
}

fn u16_at(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn u32_at(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn pe_image(is_64: bool, delayed: bool, dependency: &str) -> Vec<u8> {
    let mut data = vec![0; 0x400];
    data[..2].copy_from_slice(b"MZ");
    u32_at(&mut data, 0x3c, 0x80);
    data[0x80..0x84].copy_from_slice(b"PE\0\0");
    u16_at(&mut data, 0x84, if is_64 { 0x8664 } else { 0x14c });
    u16_at(&mut data, 0x86, 1);
    let optional_size = if is_64 { 240 } else { 224 };
    u16_at(&mut data, 0x94, optional_size as u16);
    u16_at(&mut data, 0x98, if is_64 { 0x20b } else { 0x10b });
    let directories = 0x98 + if is_64 { 112 } else { 96 };
    u32_at(&mut data, directories - 4, 16);
    let directory = directories + if delayed { 13 * 8 } else { 8 };
    u32_at(&mut data, directory, 0x1000);
    u32_at(&mut data, directory + 4, if delayed { 64 } else { 40 });
    let section = 0x98 + optional_size;
    data[section..section + 6].copy_from_slice(b".idata");
    u32_at(&mut data, section + 8, 0x200);
    u32_at(&mut data, section + 12, 0x1000);
    u32_at(&mut data, section + 16, 0x200);
    u32_at(&mut data, section + 20, 0x200);
    if delayed {
        u32_at(&mut data, 0x200, 1);
    }
    u32_at(&mut data, 0x200 + if delayed { 4 } else { 12 }, 0x1080);
    data[0x280..0x280 + dependency.len()].copy_from_slice(dependency.as_bytes());
    data
}

fn pe_forwarded_image(is_64: bool, target: &str) -> Vec<u8> {
    let mut data = pe_image(is_64, false, "unused.dll");
    let directories = 0x98 + if is_64 { 112 } else { 96 };
    data[directories..directories + 16 * 8].fill(0);
    data[0x200..].fill(0);
    u32_at(&mut data, directories, 0x1000);
    u32_at(&mut data, directories + 4, 0x100);
    u32_at(&mut data, 0x210, 1);
    u32_at(&mut data, 0x214, 1);
    u32_at(&mut data, 0x218, 1);
    u32_at(&mut data, 0x21c, 0x1040);
    u32_at(&mut data, 0x220, 0x1044);
    u32_at(&mut data, 0x224, 0x1048);
    u32_at(&mut data, 0x240, 0x1080);
    u32_at(&mut data, 0x244, 0x10c0);
    data[0x280..0x280 + target.len()].copy_from_slice(target.as_bytes());
    let export_name = b"acacia_plugin_entry_fixture";
    data[0x2c0..0x2c0 + export_name.len()].copy_from_slice(export_name);
    data
}

fn macho_image(is_64: bool, command: macho::LoadCommandType, name: &str) -> Vec<u8> {
    let header_size = if is_64 { 32 } else { 28 };
    let name_offset = match command {
        macho::LC_LOAD_DYLIB => 24,
        macho::LC_LOADFVMLIB | macho::LC_PREBOUND_DYLIB => 20,
        _ => 12,
    };
    let command_size = (name_offset + name.len() + 1 + 7) & !7;
    let mut data = vec![0; header_size + command_size];
    u32_at(&mut data, 0, if is_64 { 0xfeedfacf } else { 0xfeedface });
    u32_at(&mut data, 4, if is_64 { 0x01000007 } else { 7 });
    u32_at(&mut data, 12, 6);
    u32_at(&mut data, 16, 1);
    u32_at(&mut data, 20, command_size as u32);
    u32_at(&mut data, header_size, command.0);
    u32_at(&mut data, header_size + 4, command_size as u32);
    u32_at(&mut data, header_size + 8, name_offset as u32);
    let start = header_size + name_offset;
    data[start..start + name.len()].copy_from_slice(name.as_bytes());
    data
}

fn u64_at(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn elf64_dynamic_image(tags: &[elf::DynamicTag]) -> Vec<u8> {
    let ehdr_size = 64usize;
    let phdr_size = 56usize;
    let dyn_offset = ehdr_size + phdr_size;
    let dyn_size = (tags.len() + 1) * 16;
    let mut data = vec![0u8; dyn_offset + dyn_size];
    data[0..4].copy_from_slice(b"\x7fELF");
    data[4] = 2;
    data[5] = 1;
    data[6] = 1;
    u16_at(&mut data, 16, 3);
    u16_at(&mut data, 18, 62);
    u32_at(&mut data, 20, 1);
    u64_at(&mut data, 32, ehdr_size as u64);
    u16_at(&mut data, 52, ehdr_size as u16);
    u16_at(&mut data, 54, phdr_size as u16);
    u16_at(&mut data, 56, 1);

    u32_at(&mut data, ehdr_size, elf::PT_DYNAMIC.0);
    u64_at(&mut data, ehdr_size + 8, dyn_offset as u64);
    u64_at(&mut data, ehdr_size + 32, dyn_size as u64);
    u64_at(&mut data, ehdr_size + 40, dyn_size as u64);
    u64_at(&mut data, ehdr_size + 48, 8);

    for (index, &tag) in tags.iter().enumerate() {
        u64_at(&mut data, dyn_offset + index * 16, tag.0 as u64);
    }
    data
}

#[test]
fn elf_loader_configuration_and_audit_entries_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("importer.so");
    std::fs::write(&path, elf64_dynamic_image(&[])).unwrap();
    validate_importer_dependencies(&path).unwrap();

    for tag in [elf::DT_CONFIG, elf::DT_AUDIT, elf::DT_DEPAUDIT] {
        std::fs::write(&path, elf64_dynamic_image(&[tag])).unwrap();
        let error = validate_importer_dependencies(&path).unwrap_err();
        assert!(
            matches!(
                &error,
                ImporterDependencyError::InvalidImage { reason, .. }
                    if reason.contains("ELF loader configuration")
            ),
            "expected loader configuration rejection for tag {:#x}, got: {error}",
            tag.0
        );
    }
}
