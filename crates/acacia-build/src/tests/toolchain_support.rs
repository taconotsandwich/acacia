use std::{ffi::OsStr, path::Path, process::Command};

pub(crate) fn check(build: impl Fn(&Path) -> Command) {
    const CASE: &str = "ACACIA_TOOLCHAIN_TEST_CASE";
    if let Ok(case) = std::env::var(CASE) {
        let temp = tempfile::tempdir().unwrap();
        let engine = temp.path().join("engine");
        std::fs::create_dir(&engine).unwrap();
        if case != "missing" {
            std::fs::write(engine.join("rust-toolchain.toml"), "[toolchain]\nchannel = '1.99.0'\n").unwrap();
        }
        let command = build(&engine);
        let explicit = command
            .get_envs()
            .find(|(key, _)| *key == OsStr::new("RUSTUP_TOOLCHAIN"));
        let inherited = std::env::var_os("RUSTUP_TOOLCHAIN");
        let effective = match explicit {
            Some((_, value)) => value.map(ToOwned::to_owned),
            None => inherited,
        };
        let expected = match case.as_str() {
            "pin" => Some("1.99.0"),
            "inherited" => Some("caller-toolchain"),
            "missing" => None,
            _ => panic!("unknown case"),
        };
        assert_eq!(effective.as_deref(), expected.map(OsStr::new), "{case}");
        if case == "missing" {
            assert!(explicit.is_none(), "missing file must leave the command unchanged");
        }
        return;
    }
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    let mut failures = Vec::new();
    for case in ["pin", "inherited", "missing"] {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", name, "--nocapture", "--test-threads=1"])
            .env(CASE, case)
            .env_remove("RUSTUP_TOOLCHAIN");
        if case == "inherited" {
            command.env("RUSTUP_TOOLCHAIN", "caller-toolchain");
        }
        let output = command.output().unwrap();
        if !output.status.success() {
            failures.push(format!(
                "{case}: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        assert!(String::from_utf8_lossy(&output.stdout).contains("running 1 test"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
pub(crate) fn plugin(root: &std::path::Path) -> acacia_project::native_plugins::ResolvedNativePlugin {
    acacia_project::native_plugins::ResolvedNativePlugin {
        declared: acacia_project::native_plugins::DeclaredNativePlugin {
            key: "game".into(),
            package_name: "game".into(),
            library_name: "game".into(),
            crate_dir: root.join("../scripts"),
            cargo_manifest: toml::from_str("[features]\nserver = []\n").unwrap(),
            features: Default::default(),
        },
        workspace_root: root.join(".."),
        target_directory: root.join("../target"),
        role: acacia_asset::RuntimeRole::Client,
        links_script_api: false,
        engine_root: acacia_paths::engine_source_root(),
    }
}

pub(crate) fn context(root: &Path) -> crate::BuildContext {
    let project = root.parent().unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'toolchain-test'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let ctx = crate::BuildContext::new(
        project,
        crate::BuildProfile::Dev,
        crate::TargetPlatform::detect_host(),
        acacia_asset::RuntimeRole::Client,
        None,
    )
    .unwrap();
    std::fs::create_dir_all(ctx.paths.product_dir().join("data")).unwrap();
    std::fs::write(
        ctx.paths.product_dir().join("data/catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    ctx
}
