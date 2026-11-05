use crate::platform::TargetPlatform;
use std::path::Path;

pub(super) fn dependencies(runtime: &Path, features: &[String], target: TargetPlatform) -> String {
    if !features.iter().any(|feature| feature == "project-tests") {
        return String::new();
    }
    let crates = runtime.parent().expect("runtime lives in crates");
    let mut host_features = if target == TargetPlatform::Web {
        vec!["web"]
    } else {
        vec!["player"]
    };
    if target != TargetPlatform::Web && features.iter().any(|feature| feature == "scripting") {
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
    let sdk_features = if target == TargetPlatform::Web {
        vec![]
    } else {
        vec!["native"]
    };
    format!(
        "acacia-test-host = {{ path = \"{}\", default-features = false, features = {:?} }}\nacacia-test = {{ path = \"{}\", default-features = false, features = {:?} }}\n",
        super::toml_escape(&crates.join("acacia-test-host").display().to_string()),
        host_features,
        super::toml_escape(&crates.join("acacia-test").display().to_string()),
        sdk_features,
    )
}
