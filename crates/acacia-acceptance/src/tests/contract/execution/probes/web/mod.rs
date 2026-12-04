use std::path::PathBuf;

use super::super::toolchain::test_support::TestProbeSystem;
use super::*;

fn binary(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn installed_web(label: &str) -> (TestProbeSystem, PathBuf) {
    let mut system = TestProbeSystem::new(label);
    let path = system.root().join("path");
    let sysroot = system.root().join("rust");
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
    system.add_path_directory(path.clone());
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
        &format!("rustc reviewed\nhost: {host}\n"),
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
    system.command(cargo, &["--version"], true, "cargo reviewed\n", "");
    // The managed clang's layout: a `clang` link to its versioned driver.
    let clang = clang_driver(&system);
    system.add_file(clang.clone());
    system.add_link(path.join(binary("clang")), clang.clone());
    system.command(clang, &["--version"], true, "clang version reviewed\n", "");
    (system, target_libdir)
}

fn clang_driver(system: &TestProbeSystem) -> PathBuf {
    system.root().join("clang/23/bin").join(binary("clang-23"))
}

#[test]
fn available_web_probe_retains_actual_rustc_and_exact_target() {
    let (system, target_libdir) = installed_web("web-available");
    let ConcreteProbeResult::Available { facts, owner } = web_toolchain_probe_with(&system) else {
        panic!("complete Web toolchain must be available");
    };
    assert_eq!(
        facts,
        CapabilityProbeFacts::WebToolchain {
            rustc_path: system.root().join("rust/bin").join(binary("rustc")),
            target: WEB_RUST_TARGET.to_owned(),
        }
    );
    assert_eq!(owner.target_libdir(), target_libdir);
    assert_eq!(owner.c_compiler_path(), clang_driver(&system));
}

#[test]
fn web_probe_without_clang_on_path_is_unavailable_and_names_the_local_tool() {
    let (mut system, _) = installed_web("web-clang-absent");
    let clang = clang_driver(&system);
    system.remove_file(&clang);
    let ConcreteProbeResult::Unavailable { reason } = web_toolchain_probe_with(&system) else {
        panic!("a Web toolchain without clang must be unavailable");
    };
    assert_eq!(
        reason,
        "Web C compiler `clang` was not found on PATH; install the repository's `clang` local tool"
    );
}

#[test]
fn web_probe_with_a_failing_clang_is_failed() {
    let (mut system, _) = installed_web("web-clang-failed");
    let clang = clang_driver(&system);
    system.command(clang, &["--version"], false, "", "broken driver");
    let ConcreteProbeResult::Failed { reason } = web_toolchain_probe_with(&system) else {
        panic!("a clang that cannot report its version must fail the probe");
    };
    assert!(reason.starts_with("Web C compiler version probe"), "{reason}");
    assert!(reason.ends_with("failed: broken driver"), "{reason}");
}

#[test]
fn web_probe_with_a_clang_that_prints_no_version_is_failed() {
    let (mut system, _) = installed_web("web-clang-silent");
    let clang = clang_driver(&system);
    system.command(clang, &["--version"], true, "", "");
    let ConcreteProbeResult::Failed { reason } = web_toolchain_probe_with(&system) else {
        panic!("a clang that prints no version must fail the probe");
    };
    assert_eq!(reason, "Web C compiler version probe did not return non-empty stdout");
}

#[test]
fn missing_web_target_is_unavailable() {
    let (mut system, target_libdir) = installed_web("web-target-absent");
    system.remove_dir_tree(&target_libdir);
    assert!(matches!(
        web_toolchain_probe_with(&system),
        ConcreteProbeResult::Unavailable { .. }
    ));
}

#[test]
fn executable_rustc_failure_is_failed() {
    let (mut system, _) = installed_web("web-rustc-failed");
    let rustc = system.root().join("rust/bin").join(binary("rustc"));
    system.command(rustc, &["-vV"], false, "", "broken compiler");
    assert!(matches!(
        web_toolchain_probe_with(&system),
        ConcreteProbeResult::Failed { .. }
    ));
}
