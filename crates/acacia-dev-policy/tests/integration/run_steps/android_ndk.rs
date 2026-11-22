#![cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]

use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn android_ndk_lint_stays_in_android_and_requires_the_pinned_tools() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"
[private, metadata("id=control", "host=any", "timeout=30")]
control:
    @true

[private, group("feature-isolation")]
[metadata("id=android.lint", "host=android-ndk", "timeout=30")]
lint:
    @true
"#,
    )
    .unwrap();
    let sdk = catalog.root().join("sdk");
    fs::create_dir(&sdk).unwrap();
    let pins = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/dev-tools.toml"),
    )
    .unwrap();
    let pin = pins
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "android-ndk").then_some(value.trim().trim_matches('"'))
        })
        .unwrap();
    let host = if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    };
    let bin = sdk
        .join("ndk")
        .join(pin)
        .join("toolchains/llvm/prebuilt")
        .join(host)
        .join("bin");
    for installed in [false, true] {
        if installed {
            fs::create_dir_all(&bin).unwrap();
            for name in [
                "aarch64-linux-android26-clang",
                "aarch64-linux-android26-clang++",
                "llvm-ar",
            ] {
                let path = bin.join(name);
                fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let output = catalog
            .command(&["plan", "any", "android", "--json"])
            .env("ANDROID_HOME", &sdk)
            .env_remove("ANDROID_SDK_ROOT")
            .output()
            .unwrap();
        assert_exit(&output, 0);
        let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
        let steps = plan["steps"].as_array().unwrap();
        assert_eq!(steps.len(), if installed { 2 } else { 1 });
        if installed {
            let lint = steps
                .iter()
                .find(|step| step["id"] == "android.lint")
                .unwrap();
            assert_eq!(lint["tiers"], json!(["android", "feature-isolation"]));
            assert_eq!(plan["left_out"], json!([]));
        } else {
            assert_eq!(plan["left_out"][0]["id"], "android.lint");
            assert_eq!(plan["left_out"][0]["missing_hosts"], json!(["android-ndk"]));
        }
    }
}
