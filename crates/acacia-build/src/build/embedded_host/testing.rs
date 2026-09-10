use std::path::Path;

pub(super) fn dependencies(runtime: &Path, features: &[String]) -> String {
    if !features.iter().any(|feature| feature == "project-tests") {
        return String::new();
    }
    let crates = runtime.parent().expect("runtime lives in crates");
    let mut host_features = vec!["player"];
    if features.iter().any(|feature| feature == "scripting") {
        host_features.push("managed");
    }
    for (package, feature) in [
        ("acacia-input", "input"),
        ("acacia-rendering", "rendering"),
        ("acacia-ui", "ui"),
        ("acacia-window", "window"),
    ] {
        if features.iter().any(|enabled| enabled == package) {
            host_features.push(feature);
        }
    }
    format!(
        "acacia-test-host = {{ path = \"{}\", default-features = false, features = {:?} }}\nacacia-test = {{ path = \"{}\", default-features = false, features = [\"native\"] }}\n",
        super::toml_escape(&crates.join("acacia-test-host").display().to_string()), host_features,
        super::toml_escape(&crates.join("acacia-test").display().to_string()),
    )
}

pub(super) const MAIN: &str = r#"extern crate acacia_test;
fn main() {
    if let Err(error) = acacia_test_host::run_packaged_player() {
        eprintln!("acacia Player test host failed: {error}");
        std::process::exit(1);
    }
}
"#;
