use std::process::ExitStatus;

use super::*;
use acacia_dev_support::dev_tools::{DevTools, PINS};

#[test]
fn version_requires_three_numeric_components() {
    assert!(Version::parse("1.94", "test version").is_err());
    assert!(Version::parse("1.94.stable", "test version").is_err());
    assert_eq!(
        Version::parse("1.94.1", "test version").unwrap(),
        Version {
            major: 1,
            minor: 94,
            patch: 1,
        }
    );
}

#[test]
fn rustc_output_resolves_the_active_version() {
    assert_eq!(
        parse_rustc_output("rustc 1.94.1 (e408947bf 2026-03-25)").unwrap(),
        Version {
            major: 1,
            minor: 94,
            patch: 1,
        }
    );
    assert!(parse_rustc_output("cargo 1.94.1").is_err());
}

#[test]
fn pin_formats_deserialize_expected_fields() {
    let rust: RustToolchainFile = toml::from_str(
            "[toolchain]\nchannel = \"1.94.1\"\nprofile = \"minimal\"\ncomponents = [\"clippy\"]\ntargets = [\"wasm32-unknown-unknown\"]\n",
        )
        .unwrap();
    assert_eq!(rust.toolchain.channel, "1.94.1");
    assert_eq!(rust.toolchain.components, ["clippy"]);
    assert_eq!(rust.toolchain.targets, ["wasm32-unknown-unknown"]);

    let dotnet: GlobalJson = serde_json::from_str(
        r#"{"sdk":{"version":"10.0.401","rollForward":"disable","allowPrerelease":false}}"#,
    )
    .unwrap();
    assert_eq!(dotnet.sdk.version, "10.0.401");
    assert_eq!(dotnet.sdk.roll_forward, "disable");
    assert!(!dotnet.sdk.allow_prerelease);

    let path = Path::new("rust-toolchain.toml");
    let missing_target = require_pinned_entries(
        path,
        "targets",
        REQUIRED_RUST_TARGETS,
        &rust.toolchain.targets,
    )
    .unwrap_err();
    assert!(
        missing_target.contains("x86_64-pc-windows-gnu")
            && missing_target.contains("aarch64-linux-android")
            && !missing_target.contains("wasm32-unknown-unknown"),
        "missing-target failure must name exactly the absent triples: {missing_target}"
    );
    let missing_component = require_pinned_entries(
        path,
        "components",
        REQUIRED_RUST_COMPONENTS,
        &rust.toolchain.components,
    )
    .unwrap_err();
    assert!(
        missing_component.contains("llvm-tools-preview")
            && missing_component.contains("rustfmt")
            && !missing_component.contains("clippy"),
        "missing-component failure must name exactly the absent components: {missing_component}"
    );

    let authority = platform_rust_targets();
    for target in &authority {
        assert!(
            REQUIRED_RUST_TARGETS.contains(&target.as_str()),
            "acacia-build builds `{target}` but the pin requirement omits it"
        );
    }
    assert!(
        authority.iter().any(|i| i == "wasm32-unknown-unknown"),
        "the web platform must still carry the wasm32 triple the isolation steps build"
    );

    ToolchainPins::load(&repo_root()).expect("checked-in pins satisfy their own requirements");
}

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn platform_rust_targets() -> Vec<String> {
    let path = repo_root().join("crates/acacia-build/src/platform.rs");
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let syntax = syn::parse_file(&source)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    let mut visitor = RustTargetLiterals {
        in_rust_target: false,
        targets: Vec::new(),
    };
    syn::visit::Visit::visit_file(&mut visitor, &syntax);
    assert!(
        !visitor.targets.is_empty(),
        "{} no longer declares fixed_rust_target triples",
        path.display()
    );
    visitor.targets
}

struct RustTargetLiterals {
    in_rust_target: bool,
    targets: Vec<String>,
}

impl<'ast> syn::visit::Visit<'ast> for RustTargetLiterals {
    fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
        if function.sig.ident != "fixed_rust_target" {
            return;
        }
        self.in_rust_target = true;
        syn::visit::visit_impl_item_fn(self, function);
        self.in_rust_target = false;
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        if self.in_rust_target {
            self.targets.push(literal.value());
        }
    }
}

#[test]
fn command_rejects_arguments_before_probing() {
    assert_eq!(
        check(vec!["unexpected".to_string()]),
        Err("usage: just check toolchain".to_string())
    );
}

#[test]
fn committed_tool_pins_are_non_empty() {
    let DevTools {
        cargo_deny,
        cargo_hack,
        cargo_llvm_cov,
        cargo_machete,
        cargo_mutants,
        docfx,
        just,
        kani_verifier,
        mdbook,
        miri_toolchain,
        sccache,
    } = &*PINS;
    for pin in [
        cargo_deny,
        cargo_hack,
        cargo_llvm_cov,
        cargo_machete,
        cargo_mutants,
        docfx,
        just,
        kani_verifier,
        mdbook,
        miri_toolchain,
        sccache,
    ] {
        assert!(
            !pin.is_empty(),
            "every pin in .config/dev-tools.toml must be non-empty"
        );
    }
}

#[test]
fn tools_must_name_their_pin_as_a_whole_word() {
    for (tool, pin, output) in [
        ("cargo-deny", "0.20.2", "cargo-deny 0.20.2\n"),
        ("cargo-machete", "0.9.2", "0.9.2\n"),
        (
            "cargo-nextest",
            "0.9.144",
            "cargo-nextest 0.9.144 (9718c77af 2026-09-10)\n",
        ),
        ("just", "1.58.0", "just 1.58.0\n"),
        ("sccache", "0.19.0", "sccache 0.19.0\n"),
        ("mdbook", "0.5.4", "mdbook v0.5.4\n"),
    ] {
        assert_eq!(
            check_tool(tool, pin, Ok(output.to_string())),
            Ok(format!("{tool} {pin}"))
        );
    }
    assert_eq!(
        check_tool(
            "cargo-deny",
            "0.20.2",
            Ok("cargo-deny 0.20.1\n".to_string())
        ),
        Err("cargo-deny 0.20.2: found \"cargo-deny 0.20.1\"".to_string())
    );
    assert_eq!(
        check_tool("just", "1.58.0", Ok("just 1.57.0\n".to_string())),
        Err("just 1.58.0: found \"just 1.57.0\"".to_string())
    );
    for (tool, pin, output) in [
        ("cargo-hack", "0.6.45", "cargo-hack 0.6.450\n"),
        ("cargo-hack", "0.6.45", ""),
        ("just", "1.58.0", "just 1.58.01\n"),
        ("mdbook", "0.5.4", "mdbook v0.5.40\n"),
        ("mdbook", "0.5.4", "mdbook v0.5.3\n"),
    ] {
        assert!(check_tool(tool, pin, Ok(output.to_string())).is_err());
    }
}

#[test]
fn standalone_cargo_tools_report_the_pin_and_exact_install_command() {
    for (tool, pin, other) in [
        ("just", "1.59.0", "1.58.0"),
        ("sccache", "0.19.0", "0.20.1"),
        ("mdbook", "0.5.4", "0.5.3"),
    ] {
        let prefix = if tool == "mdbook" { "v" } else { "" };
        assert_eq!(
            check_cargo_executable(tool, pin, Ok(format!("{tool} {prefix}{pin}\n"))),
            Ok(format!("{tool} {pin}"))
        );
        assert_eq!(
            check_cargo_executable(tool, pin, Ok(format!("{tool} {prefix}{other}\n"))),
            Err(format!(
                "{tool} {pin}: found {tool_version:?}; cargo install --locked {tool} --version {pin}",
                tool_version = format!("{tool} {prefix}{other}")
            ))
        );
        assert_eq!(
            check_cargo_executable(tool, pin, Err("executable missing".into())),
            Err(format!(
                "{tool} {pin}: executable missing; cargo install --locked {tool} --version {pin}"
            ))
        );
    }
}

#[test]
fn a_tool_that_cannot_start_is_reported_by_name() {
    let error = io::Error::from(io::ErrorKind::NotFound);
    let expected = format!("node: could not run `node --version`: {error}");
    assert_eq!(
        check_node(captured_stdout("node --version", Err(error))),
        Err(expected)
    );
}

#[cfg(unix)]
#[test]
fn a_failed_probe_names_its_exit_status_and_first_error_line() {
    use std::os::unix::process::ExitStatusExt;

    let output = Output {
        status: ExitStatus::from_raw(101 << 8),
        stdout: Vec::new(),
        stderr: b"\nerror: no such command: `deny`\n\nhelp: view all installed commands\n".to_vec(),
    };
    assert_eq!(
        check_tool(
            "cargo-deny",
            "0.20.2",
            captured_stdout("cargo deny --version", Ok(output))
        ),
        Err(
            "cargo-deny 0.20.2: `cargo deny --version` failed with exit status 101: \
             error: no such command: `deny`"
                .to_string()
        )
    );
}

#[test]
fn a_successful_probe_returns_its_stdout() {
    let output = Output {
        status: ExitStatus::default(),
        stdout: b"v26.10.0\n".to_vec(),
        stderr: Vec::new(),
    };
    assert_eq!(
        check_node(captured_stdout("node --version", Ok(output))),
        Ok("node v26.10.0".to_string())
    );
}

#[test]
fn kani_requires_the_pinned_plugin_and_its_cbmc() {
    let cbmc = acacia_dev_support::kani_setup::CBMC_VERSION;
    assert_eq!(
        check_kani(
            "0.68.0",
            Ok(format!(
                "Kani Rust Verifier 0.68.0 (cargo plugin)\nCBMC {cbmc}\n"
            ))
        ),
        Ok("cargo-kani 0.68.0".to_string())
    );
    for output in [
        format!("Kani Rust Verifier 0.67.0 (cargo plugin)\nCBMC {cbmc}\n"),
        "Kani Rust Verifier 0.68.0 (cargo plugin)\nCBMC 6.10.0\n".to_string(),
        "Kani Rust Verifier 0.68.0 (cargo plugin)\n".to_string(),
    ] {
        assert!(check_kani("0.68.0", Ok(output)).is_err());
    }
    let failure = check_kani("0.68.0", Err("no such command: `kani`".to_string())).unwrap_err();
    assert_eq!(failure, "cargo-kani 0.68.0: no such command: `kani`");
}

#[test]
fn miri_needs_its_component_and_rust_src() {
    let toolchain = "nightly-2026-04-15";
    let installed = [
        "cargo-aarch64-apple-darwin",
        "miri-aarch64-apple-darwin",
        "rust-src",
        "rust-std-aarch64-apple-darwin",
        "rustc-aarch64-apple-darwin",
    ]
    .join("\n");
    assert_eq!(
        check_miri(toolchain, Ok(installed)),
        Ok(format!("miri toolchain {toolchain}"))
    );
    assert_eq!(
        check_miri(toolchain, Ok("rustc-aarch64-apple-darwin\n".to_string())),
        Err(format!(
            "miri toolchain {toolchain}: missing miri, rust-src"
        ))
    );
    assert_eq!(
        check_miri(toolchain, Ok("miri-aarch64-apple-darwin\n".to_string())),
        Err(format!("miri toolchain {toolchain}: missing rust-src"))
    );
    assert!(check_miri(toolchain, Err("toolchain is not installed".to_string())).is_err());
}

#[cfg(unix)]
#[test]
fn a_missing_miri_toolchain_is_reported_as_not_installed() {
    use std::os::unix::process::ExitStatusExt;

    let output = Output {
        status: ExitStatus::from_raw(1 << 8),
        stdout: Vec::new(),
        stderr: b"error: toolchain 'nightly-2026-04-15-aarch64-apple-darwin' is not installed\n\
help: run `rustup toolchain install nightly-2026-04-15-aarch64-apple-darwin` to install it\n"
            .to_vec(),
    };
    let label = "rustup component list --installed --toolchain nightly-2026-04-15";
    assert_eq!(
        check_miri("nightly-2026-04-15", captured_stdout(label, Ok(output))),
        Err(format!(
            "miri toolchain nightly-2026-04-15: `{label}` failed with exit status 1: \
             error: toolchain 'nightly-2026-04-15-aarch64-apple-darwin' is not installed"
        ))
    );
}

#[test]
fn chrome_for_testing_must_be_the_pinned_build_its_variable_names() {
    use acacia_chrome_for_testing::{Missing, version};

    let version = version();
    assert_eq!(
        check_chrome_for_testing(Ok(std::path::PathBuf::from("/opt/chrome"))),
        Ok(format!("Chrome for Testing {version}"))
    );
    assert_eq!(
        check_chrome_for_testing(Err(Missing::NotConfigured)),
        Err(format!(
            "ACACIA_CHROME_FOR_TESTING_PATH is not set; install Chrome for Testing {version} \
             and set it to the browser executable"
        ))
    );
    assert_eq!(
        check_chrome_for_testing(Err(Missing::Misconfigured(
            "/opt/chrome is not a file".into()
        ))),
        Err(format!(
            "ACACIA_CHROME_FOR_TESTING_PATH does not name Chrome for Testing {version}: \
             /opt/chrome is not a file"
        ))
    );
}

#[cfg(unix)]
#[test]
fn probes_never_let_rustup_install_a_toolchain() {
    assert_eq!(
        probe(
            &repo_root(),
            command("sh", &["-c", "printf %s \"$RUSTUP_AUTO_INSTALL\""])
        ),
        Ok("0".to_string())
    );
}

#[test]
fn rustc_and_dotnet_must_match_their_pins() {
    let rust = Version::parse("1.94.1", "test version").unwrap();
    assert_eq!(
        check_rustc(rust, Ok("rustc 1.94.1\n".to_string())),
        Ok("rustc 1.94.1".to_string())
    );
    assert_eq!(
        check_rustc(rust, Ok("rustc 1.94.0\n".to_string())),
        Err("rustc 1.94.1 (rust-toolchain.toml): found 1.94.0".to_string())
    );
    let dotnet = Version::parse("10.0.400", "test version").unwrap();
    assert_eq!(
        check_dotnet(dotnet, Ok("10.0.400\n".to_string())),
        Ok("dotnet SDK 10.0.400".to_string())
    );
    assert_eq!(
        check_dotnet(dotnet, Ok("10.0.401\n".to_string())),
        Err("dotnet SDK 10.0.400 (global.json): found 10.0.401".to_string())
    );
}

#[test]
fn every_failure_is_reported_before_the_hint_appears_once() {
    let failures = [
        "miri toolchain nightly-2026-04-15: missing miri, rust-src",
        "dotnet SDK 10.0.400 (global.json): found 10.0.401",
    ];
    assert_eq!(
        report(vec![
            Ok("cargo-deny 0.20.2".to_string()),
            Err(failures[0].to_string()),
            Err(failures[1].to_string()),
        ]),
        Err(format!(
            "2 toolchain pin check(s) failed:\n  {}\n  {}\n{INSTALL_HINT}",
            failures[0], failures[1]
        ))
    );
    assert_eq!(
        report(vec![
            Ok("rustc 1.94.1".to_string()),
            Ok("node v26.10.0".to_string()),
        ]),
        Ok("active toolchains and tools satisfy pins: rustc 1.94.1, node v26.10.0".to_string())
    );
}
