use super::*;

const LIBRARY: &str = "c_plugin";

#[cfg(unix)]
fn host_target() -> &'static str {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        host => panic!("no target triple for test host {host:?}"),
    }
}

/// The public header's C fixture, compiled for this machine.
#[cfg(unix)]
fn c_library(directory: &Path) -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let library = directory.join(crate::dylib_filename("c_plugin"));
    let output = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-fvisibility=hidden", "-I"])
        .arg(manifest_dir.join("include"))
        .arg(manifest_dir.join("tests/fixtures/c-plugin/c_plugin.c"))
        .arg("-o")
        .arg(&library)
        .output()
        .expect("prebuilt library tests require cc");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    library
}

#[cfg(unix)]
#[test]
fn a_library_built_for_its_target_passes() {
    let directory = tempfile::tempdir().unwrap();
    let library = c_library(directory.path());
    validate_prebuilt_library(&library, host_target(), LIBRARY).unwrap();
}

#[cfg(unix)]
#[test]
fn a_library_listed_under_another_cpu_fails() {
    let directory = tempfile::tempdir().unwrap();
    let library = c_library(directory.path());
    let other = match std::env::consts::ARCH {
        "aarch64" => host_target().replacen("aarch64", "x86_64", 1),
        _ => host_target().replacen("x86_64", "aarch64", 1),
    };
    assert!(matches!(
        validate_prebuilt_library(&library, &other, LIBRARY),
        Err(PrebuiltLibraryError::ArchitectureMismatch { target, .. }) if target == other
    ));
}

#[cfg(unix)]
#[test]
fn a_library_listed_under_another_system_fails() {
    let directory = tempfile::tempdir().unwrap();
    let library = c_library(directory.path());
    let other = format!("{}-pc-windows-msvc", std::env::consts::ARCH);
    assert!(matches!(
        validate_prebuilt_library(&library, &other, LIBRARY),
        Err(PrebuiltLibraryError::FormatMismatch { .. })
    ));
}

#[cfg(unix)]
#[test]
fn a_library_without_the_entry_fails() {
    let directory = tempfile::tempdir().unwrap();
    let library = c_library(directory.path());
    assert!(matches!(
        validate_prebuilt_library(&library, host_target(), "other-plugin"),
        Err(PrebuiltLibraryError::MissingEntry { entry, .. }) if entry == "acacia_plugin_entry_other_plugin"
    ));
}

#[test]
fn a_universal_library_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let library = directory.path().join("libc_plugin.dylib");
    std::fs::write(&library, [0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    assert!(matches!(
        validate_prebuilt_library(&library, "aarch64-apple-darwin", LIBRARY),
        Err(PrebuiltLibraryError::Universal { .. })
    ));
}

#[test]
fn targets_without_shared_libraries_cannot_be_checked() {
    let directory = tempfile::tempdir().unwrap();
    let library = directory.path().join("library");
    std::fs::write(&library, b"unused").unwrap();
    for target in [
        "wasm32-unknown-unknown",
        "riscv64gc-unknown-none-elf",
        "aarch64-apple-ios",
        "armv7-unknown-linux-gnueabihf",
    ] {
        assert!(matches!(
            validate_prebuilt_library(&library, target, LIBRARY),
            Err(PrebuiltLibraryError::UnsupportedTarget { .. })
        ));
    }
}

#[test]
fn library_file_names_follow_cargo() {
    let cases = [
        ("aarch64-apple-darwin", Some("libfast_noise.dylib")),
        ("x86_64-unknown-linux-gnu", Some("libfast_noise.so")),
        ("aarch64-linux-android", Some("libfast_noise.so")),
        ("x86_64-pc-windows-msvc", Some("fast_noise.dll")),
        ("aarch64-apple-ios", None),
        ("wasm32-unknown-unknown", None),
    ];
    for (target, expected) in cases {
        assert_eq!(
            prebuilt_library_file_name("fast-noise", target).as_deref(),
            expected,
            "{target}"
        );
    }
}

#[test]
fn target_architecture_maps_known_x86_and_arm_architectures() {
    for (target, expected) in [
        ("aarch64-unknown-linux-gnu", Some(Architecture::Aarch64)),
        ("x86_64-pc-windows-msvc", Some(Architecture::X86_64)),
        ("i586-unknown-linux-gnu", Some(Architecture::I386)),
        ("i686-pc-windows-gnu", Some(Architecture::I386)),
        ("riscv64gc-unknown-linux-gnu", None),
    ] {
        assert_eq!(target_architecture(target), expected, "{target}");
    }
}
