use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

const UI_PACKAGES: [&str; 5] = [
    "acacia-core",
    "acacia-input",
    "acacia-rendering",
    "acacia-ui",
    "acacia-window",
];

fn plan_output(format: &str) -> String {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev-packages"))
        .current_dir(workspace)
        .args(["plan", "--engine-profile", "acacia-ui", "--format", format])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "plan failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn shell_plan_includes_acceptance_package_features() {
    let output = plan_output("shell");
    let expected = format!("acceptance_cargo_features={}", UI_PACKAGES.join(","));

    assert!(output.lines().any(|line| line == expected));
}

#[test]
fn json_plan_includes_acceptance_package_features() {
    let plan: Value = serde_json::from_str(&plan_output("json")).unwrap();

    assert_eq!(plan["acceptanceCargoFeatures"], json!(UI_PACKAGES));
}
