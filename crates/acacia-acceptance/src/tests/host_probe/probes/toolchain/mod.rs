use super::{
    HostProbeSystem, MAX_PROBE_DIRECTORY_ENTRIES, ProbeIssue, ProbeSystem, WEB_RUST_TARGET, resolve_rust_target,
    test_support::TestProbeSystem,
};

fn binary(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn installed_rust_target(label: &str) -> (TestProbeSystem, std::path::PathBuf) {
    let mut system = TestProbeSystem::new(label);
    let path = system.root().join("path");
    let sysroot = system.root().join("toolchain");
    let rustc_shim = path.join(binary("rustc"));
    let rustc = sysroot.join("bin").join(binary("rustc"));
    let cargo = sysroot.join("bin").join(binary("cargo"));
    let host = "x86_64-unknown-linux-gnu";
    let rust_lld = sysroot
        .join("lib/rustlib")
        .join(host)
        .join("bin")
        .join(binary("rust-lld"));
    let target_libdir = sysroot.join("lib/rustlib").join(WEB_RUST_TARGET).join("lib");
    system.add_path_directory(path);
    for file in [
        rustc_shim.clone(),
        rustc.clone(),
        cargo.clone(),
        rust_lld.clone(),
        target_libdir.join("libcore-reviewed.rlib"),
        target_libdir.join("libstd-reviewed.rlib"),
    ] {
        system.add_file(file);
    }
    system.command(
        rustc_shim,
        &["--print", "sysroot"],
        true,
        &format!("{}\n", sysroot.display()),
        "",
    );
    system.command(
        rustc.clone(),
        &["-vV"],
        true,
        &format!("rustc 1.90.0\nhost: {host}\n"),
        "",
    );
    system.command(rust_lld, &["-flavor", "wasm", "--version"], true, "LLD reviewed\n", "");
    system.command(
        rustc.clone(),
        &["--target", WEB_RUST_TARGET, "--print", "target-libdir"],
        true,
        &format!("{}\n", target_libdir.display()),
        "",
    );
    system.successful_target_compilation(rustc, WEB_RUST_TARGET);
    system.command(cargo, &["--version"], true, "cargo 1.90.0\n", "");
    (system, target_libdir)
}

#[test]
fn rust_target_probe_retains_actual_compiler_and_target_libdir() {
    let (system, target_libdir) = installed_rust_target("available-web");
    let observed = resolve_rust_target(&system, WEB_RUST_TARGET).unwrap();

    assert_eq!(
        observed.rustc.canonical_path(),
        system.root().join("toolchain/bin").join(binary("rustc"))
    );
    assert_eq!(
        observed.cargo.canonical_path(),
        system.root().join("toolchain/bin").join(binary("cargo"))
    );
    assert_eq!(observed.target_libdir, target_libdir);
    assert_eq!(
        observed.external_linker.unwrap().canonical_path(),
        system
            .root()
            .join("toolchain/lib/rustlib/x86_64-unknown-linux-gnu/bin")
            .join(binary("rust-lld"))
    );
}

#[test]
fn absent_target_is_unavailable() {
    let (mut absent, target_libdir) = installed_rust_target("absent-web");
    absent.remove_dir_tree(&target_libdir);
    assert!(matches!(
        resolve_rust_target(&absent, WEB_RUST_TARGET),
        Err(ProbeIssue::Unavailable(_))
    ));
}

#[test]
fn target_library_filenames_cannot_hide_a_compile_failure() {
    let (mut system, _) = installed_rust_target("fake-library-names");
    let rustc = system.root().join("toolchain/bin").join(binary("rustc"));
    system.target_compilation(
        rustc,
        WEB_RUST_TARGET,
        false,
        Vec::new(),
        "invalid metadata in libstd-reviewed.rlib",
    );

    let error = resolve_rust_target(&system, WEB_RUST_TARGET).unwrap_err();
    match error {
        ProbeIssue::Failed(reason) => {
            assert!(reason.contains("could not compile a minimal crate"));
            assert!(reason.contains("invalid metadata"));
        }
        ProbeIssue::Unavailable(reason) => {
            panic!("expected failed probe, got unavailable: {reason}")
        }
    }
}

#[test]
fn corrupt_web_compile_output_is_failed() {
    let (mut system, _) = installed_rust_target("corrupt-web-output");
    let rustc = system.root().join("toolchain/bin").join(binary("rustc"));
    system.target_compilation(rustc, WEB_RUST_TARGET, true, b"not WebAssembly".to_vec(), "");

    let error = resolve_rust_target(&system, WEB_RUST_TARGET).unwrap_err();
    match error {
        ProbeIssue::Failed(reason) => assert!(reason.contains("invalid WebAssembly")),
        ProbeIssue::Unavailable(reason) => {
            panic!("expected failed probe, got unavailable: {reason}")
        }
    }
}

#[test]
fn target_compile_execution_error_is_failed() {
    let (mut system, _) = installed_rust_target("target-compile-timeout");
    let rustc = system.root().join("toolchain/bin").join(binary("rustc"));
    system.target_compilation_error(
        rustc,
        WEB_RUST_TARGET,
        std::io::ErrorKind::TimedOut,
        "bounded compile timed out",
    );

    let error = resolve_rust_target(&system, WEB_RUST_TARGET).unwrap_err();
    match error {
        ProbeIssue::Failed(reason) => {
            assert!(reason.contains("compile probe could not execute"));
            assert!(reason.contains("timed out"));
        }
        ProbeIssue::Unavailable(reason) => {
            panic!("expected failed probe, got unavailable: {reason}")
        }
    }
}

#[test]
fn missing_unconfigured_rustc_is_unavailable() {
    let system = TestProbeSystem::new("missing-rustc");
    assert!(matches!(
        resolve_rust_target(&system, WEB_RUST_TARGET),
        Err(ProbeIssue::Unavailable(_))
    ));
}

#[test]
fn configured_but_missing_rustc_is_failed() {
    let mut system = TestProbeSystem::new("bad-rustc");
    system.set_var("RUSTC", system.root().join("missing-rustc").into_os_string());
    assert!(matches!(
        resolve_rust_target(&system, WEB_RUST_TARGET),
        Err(ProbeIssue::Failed(_))
    ));
}

#[test]
fn host_probe_directory_inventory_is_bounded_before_collection() {
    let root = tempfile::tempdir().unwrap();
    for index in 0..=MAX_PROBE_DIRECTORY_ENTRIES {
        std::fs::write(root.path().join(format!("entry-{index:04}")), b"x").unwrap();
    }
    let error = HostProbeSystem.read_dir(root.path()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(error.to_string().contains("entry limit"));
}

#[test]
fn target_compile_source_text_covers_web_and_android_probes() {
    let web = super::source_text(super::WEB_RUST_TARGET).unwrap();
    assert!(web.contains("fn main()"), "{web}");
    let android = super::source_text(super::ANDROID_RUST_TARGET).unwrap();
    assert!(android.contains("acacia_target_probe"), "{android}");
    assert_eq!(
        super::source_text("x86_64-unknown-linux-gnu").unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
}
