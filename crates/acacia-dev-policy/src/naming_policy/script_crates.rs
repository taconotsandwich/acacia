//! Crate-to-assembly mapping and portable feature sets for Rust crates whose
//! `pub mod script` participates in the Rust <-> C# twin check.
//!
//! Any crate without a `pub mod script` contributes nothing to the twin list.

/// Target C# assembly for a Rust workspace crate's `pub mod script` exports.
///
/// Only crates that target `Acacia.Editor` or `Acacia.Testing` need explicit
/// entries; every other crate maps to `Acacia.Engine`.
const TARGET_ASSEMBLY_MAP: &[(&str, &str)] = &[
    ("acacia-editor-rs", "Acacia.Editor"),
    ("acacia-editor", "Acacia.Editor"),
    ("acacia-editor-host", "Acacia.Editor"),
    ("acacia-test", "Acacia.Testing"),
    ("acacia-test-derive", "Acacia.Testing"),
];

/// Portable Cargo features enabled when running `cargo-public-api` on crates
/// whose script-facing items are feature-gated (without pulling host-only OS
/// or audio backends).
const PORTABLE_CRATE_FEATURES: &[(&str, &str)] = &[
    (
        "acacia-script-rs",
        "std,plugin,ui,profiler,replication,assets,node-components,dimension-2d,dimension-3d",
    ),
    (
        "acacia-script-host",
        "std,plugin,ui,profiler,replication,assets,node-components,dimension-2d,dimension-3d",
    ),
    ("acacia-core", "std"),
    ("acacia-value", "std"),
    ("acacia-curve", "std"),
    ("acacia-ecs", "std,dimension-2d,dimension-3d"),
    ("acacia-app", "std,console,dimension-2d,dimension-3d"),
    ("acacia-asset", "std"),
    ("acacia-loader", "std"),
    (
        "acacia-node",
        "std,console,dimension-2d,dimension-3d,managed-scripting,scripting",
    ),
    ("acacia-tree", "std"),
    ("acacia-zone", "dimension-2d,dimension-3d"),
    ("acacia-input", "action-maps"),
    ("acacia-gizmos", "dimension-2d,dimension-3d"),
    ("acacia-gpu", "compute"),
    ("acacia-render2d", "render,lighting-2d"),
    ("acacia-post", "post3d"),
    ("acacia-environment", "runtime,runtime-render"),
    ("acacia-water", "runtime-render,physics-3d"),
    ("acacia-cloth", "runtime,runtime-render"),
    ("acacia-animation2d", "render"),
    ("acacia-animation3d", "runtime,runtime-render,physics"),
    ("acacia-audio-device", "script-bridge"),
    ("acacia-audio-effects", "convolution"),
    (
        "acacia-audio-event",
        "dimension-2d,dimension-3d,analysis,convolution,hrtf,script-bridge",
    ),
    ("acacia-audio-event-model", "convolution"),
    ("acacia-audio-voice", "convolution"),
    ("acacia-audio-analysis", "analysis"),
    ("acacia-audio-source-graph", "convolution"),
    ("acacia-navigation2d", "physics-2d"),
    (
        "acacia-net",
        "dimension-2d,dimension-3d,native-script-replication,script-bridge",
    ),
    ("acacia-particles2d", "physics-2d"),
    ("acacia-particles3d", "physics-3d"),
    (
        "acacia-terrain",
        "terrain2d,terrain3d,dimension-2d,dimension-3d,render-2d,render-3d,physics-2d,physics-3d",
    ),
    (
        "acacia-tilemap",
        "tilemap2d,tilemap3d,dimension-3d,render,render-3d,physics-2d,physics-3d,navigation-2d,navigation-3d",
    ),
    (
        "acacia-tween",
        "dimension-2d,dimension-3d,camera-2d,camera-3d,material,audio,ui",
    ),
    ("acacia-video", "ui"),
    ("acacia-editor-rs", "plugin,graph"),
    ("acacia-test", "native"),
];

/// Return the C# assembly (`Acacia.Engine`, `Acacia.Editor`, or
/// `Acacia.Testing`) that `package`'s `pub mod script` items twin against.
pub fn target_assembly_for_crate(package: &str) -> &'static str {
    for &(name, assembly) in TARGET_ASSEMBLY_MAP {
        if name == package {
            return assembly;
        }
    }
    if package.ends_with("-editor") {
        return "Acacia.Editor";
    }
    "Acacia.Engine"
}

/// Return the portable Cargo feature list to pass to `cargo-public-api` for
/// `package`, or an empty string if defaults suffice.
pub fn features_for_crate(package: &str) -> &'static str {
    for &(name, features) in PORTABLE_CRATE_FEATURES {
        if name == package {
            return features;
        }
    }
    ""
}
