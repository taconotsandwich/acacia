use super::matrix::Target;

// Bare host foundation from acacia-boot's normal graph and the no_std library
// contracts. Empty selections still check the library with defaults disabled.
// std-only/authoring features stay in the supported desktop matrix.
pub(super) fn bare(package: &str) -> Option<&'static [&'static str]> {
    match package {
        "acacia" => Some(&["acacia-core"]),
        "acacia-api-desc"
        | "acacia-asset"
        | "acacia-collections"
        | "acacia-core"
        | "acacia-engine-identity"
        | "acacia-events"
        | "acacia-ffi-abi"
        | "acacia-loader"
        | "acacia-reflect"
        | "acacia-curve"
        | "acacia-value" => Some(&[]),
        "acacia-binary" => Some(&["typed-payload-encoding"]),
        "acacia-app" | "acacia-ecs" | "acacia-spline" => Some(&["dimension-2d", "dimension-3d"]),
        "acacia-node" => Some(&["dimension-2d", "dimension-3d", "node-references", "scripting"]),
        "acacia-script-host" | "acacia-script-rs" => Some(&["plugin", "dimension-2d", "dimension-3d"]),
        "acacia-script-fields" | "acacia-scripting-core" => Some(&["dimension-2d", "dimension-3d"]),
        "acacia-script-time" => Some(&["host-time"]),
        "acacia-dylib" => Some(&["host-symbol"]),
        "acacia-boot" => Some(&["bare", "dimension-2d", "dimension-3d", "tracing-max-off"]),
        "acacia-boot-linkcheck" => Some(&["bare"]),
        _ => None,
    }
}

pub(super) fn desktop(package: &str, target: Target) -> Vec<&'static str> {
    let selected: &[&str] = match package {
        "acacia" => &[
            "std",
            "acacia-physics2d",
            "acacia-physics3d",
            "acacia-rendering2d",
            "acacia-rendering3d",
        ],
        "acacia-app" => &[
            "std",
            "dimension-2d",
            "dimension-3d",
            "native-plugin-dylib",
            "native-plugin-embedded",
        ],
        "acacia-ecs" => &["std", "parallel", "dimension-2d", "dimension-3d"],
        "acacia-node" => &[
            "std",
            "scripting",
            "managed-scripting",
            "node-references",
            "dimension-2d",
            "dimension-3d",
        ],
        "acacia-script-host" | "acacia-script-rs" => &["std", "plugin", "assets", "dimension-2d", "dimension-3d"],
        "acacia-script-fields" => &["std", "managed", "dimension-2d", "dimension-3d"],
        "acacia-scripting-core" => &["std", "assets", "managed", "dimension-2d", "dimension-3d"],
        "acacia-script-time" => &["std", "host-time", "managed"],
        "acacia-loader" => &[
            "std",
            "async-loading",
            "lockfree-handles",
            "concurrent-registry",
            "hot-reload",
        ],
        "acacia-dylib" => &["std", "loader", "host-symbol", "hot-reload"],
        "acacia-runtime" => &[
            "dimension-2d",
            "dimension-3d",
            "acacia-rendering2d",
            "acacia-rendering3d",
            "scripting-rs",
            "native-plugin-dylib",
            "native-plugin-embedded",
        ],
        "acacia-editor-app" => &[
            "editor-package-acacia-editor",
            "editor-package-acacia-rendering2d",
            "editor-package-acacia-rendering3d",
            "editor-package-acacia-physics2d",
            "editor-package-acacia-physics3d",
        ],
        _ => &[],
    };
    let mut selected = selected.to_vec();
    if target != Target::Windows
        && matches!(
            package,
            "acacia-app"
                | "acacia-ecs"
                | "acacia-node"
                | "acacia-scripting-core"
                | "acacia-loader"
                | "acacia-physics2d"
                | "acacia-physics3d"
        )
    {
        selected.push("authoring");
    }
    if package == "acacia-runtime" {
        match target {
            Target::Linux => selected.extend(["linux-x11", "linux-wayland"]),
            Target::Macos => selected.push("editor-host"),
            Target::Windows | Target::Bare => {}
        }
    }
    selected
}
