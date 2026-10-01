use super::*;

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
        authority.contains(&"wasm32-unknown-unknown".to_string()),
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
