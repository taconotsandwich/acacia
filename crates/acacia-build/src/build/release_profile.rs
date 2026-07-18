//! Single source of truth for the release cargo profile a game build uses.
//!
//! The engine workspace's `[profile.release]` carries the same size-tuned
//! defaults, so an unconfigured `[build.release]` changes nothing; when a
//! project overrides a knob, the override is injected into the cargo
//! invocation through cargo's `CARGO_PROFILE_RELEASE_*` environment
//! configuration, which merges over the workspace manifest. The generated
//! inline-host workspace (see `inline_host`) emits its own `[profile.*]`
//! tables from the same knobs so the two graphs can never drift.

use acacia_project::manifest::{BuildReleaseSection, PanicStrategy};

/// Hot-path crates pinned at full `opt-level = 3` under the size-tuned
/// release global, so the smaller-code default never slows the
/// render/physics/ECS inner loops. Kept in lockstep with the
/// `[profile.release.package.*]` overrides in the engine workspace
/// Cargo.toml.
pub(super) const HOT_PATH_OPT3_PACKAGES: [&str; 13] = [
    "acacia-ecs",
    "acacia-render",
    "acacia-gpu",
    "acacia-physics3d",
    "acacia-physics3d-rapier",
    "acacia-material",
    "rapier3d",
    "rapier2d",
    "acacia-physics2d",
    "acacia-physics2d-rapier",
    "acacia-render2d",
    "acacia-animation",
    "acacia-mesh",
];

/// Cargo profile environment overrides for a release build, derived from the
/// project's `[build.release]` knobs. Applied to every release cargo
/// invocation that compiles the game runtime; cargo merges them over the
/// workspace manifest's `[profile.release]`, so default knobs (which equal
/// the manifest values) leave the build byte-identical.
///
/// `panic` is emitted only for the non-default `"abort"`: the workspace
/// profile deliberately carries no `panic` key (unwinding is load-bearing
/// for the scripting FFI), and injecting an explicit `unwind` would
/// needlessly fork the resolved profile from an ordinary workspace build.
pub(super) fn release_profile_cargo_env(
    release: &BuildReleaseSection,
) -> Vec<(&'static str, String)> {
    let mut env = vec![
        (
            "CARGO_PROFILE_RELEASE_OPT_LEVEL",
            release.opt_level.as_cargo_str().to_string(),
        ),
        (
            "CARGO_PROFILE_RELEASE_LTO",
            release.lto.as_cargo_str().to_string(),
        ),
        (
            "CARGO_PROFILE_RELEASE_STRIP",
            release.strip.as_cargo_str().to_string(),
        ),
    ];
    if release.panic == PanicStrategy::Abort {
        env.push(("CARGO_PROFILE_RELEASE_PANIC", "abort".to_string()));
    }
    env
}

/// The complete `[profile.release]` table set for a generated single-crate
/// workspace, rendered from the `[build.release]` knobs: the global knobs,
/// the fixed `codegen-units = 1`, and the hot-path per-package `opt-level`
/// pins. Mirrors the engine workspace's own release tables for default knobs.
// The inline-host generator adopts this emission next (its verbatim
// workspace-profile copy is replaced by this function); until then only the
// unit tests consume it. `expect` self-polices: the wiring commit must drop
// the attribute or get an unfulfilled-expectation warning.
#[cfg_attr(not(test), expect(dead_code))]
pub(super) fn release_profile_tables_toml(release: &BuildReleaseSection) -> String {
    let mut toml = String::from("[profile.release]\n");
    toml.push_str(&format!(
        "opt-level = {}\n",
        release.opt_level.as_toml_value()
    ));
    toml.push_str(&format!("lto = {}\n", release.lto.as_toml_value()));
    toml.push_str("codegen-units = 1\n");
    toml.push_str(&format!("strip = \"{}\"\n", release.strip.as_cargo_str()));
    if release.panic == PanicStrategy::Abort {
        toml.push_str("panic = \"abort\"\n");
    }
    for package in HOT_PATH_OPT3_PACKAGES {
        toml.push_str(&format!(
            "\n[profile.release.package.{package}]\nopt-level = 3\n"
        ));
    }
    toml
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_project::manifest::{Lto, OptLevel, StripMode};

    #[test]
    fn default_knobs_render_the_size_tuned_shipping_profile() {
        let toml = release_profile_tables_toml(&BuildReleaseSection::default());
        assert!(toml.starts_with("[profile.release]\n"));
        assert!(toml.contains("opt-level = \"s\"\n"));
        assert!(toml.contains("lto = \"fat\"\n"));
        assert!(toml.contains("codegen-units = 1\n"));
        assert!(toml.contains("strip = \"symbols\"\n"));
        // Unwinding stays the cargo default: no panic key at all.
        assert!(!toml.contains("panic"));
        for package in HOT_PATH_OPT3_PACKAGES {
            assert!(
                toml.contains(&format!(
                    "[profile.release.package.{package}]\nopt-level = 3\n"
                )),
                "missing hot-path pin for {package}"
            );
        }
        // No stray dist table can ever come back out of this emitter.
        assert!(!toml.contains("dist"));
    }

    #[test]
    fn overridden_knobs_render_cargo_syntax() {
        let release = BuildReleaseSection {
            opt_level: OptLevel::O3,
            lto: Lto::ThinLocal,
            strip: StripMode::None,
            panic: PanicStrategy::Abort,
            ..BuildReleaseSection::default()
        };
        let toml = release_profile_tables_toml(&release);
        assert!(toml.contains("opt-level = 3\n"));
        assert!(toml.contains("lto = false\n"));
        assert!(toml.contains("strip = \"none\"\n"));
        assert!(toml.contains("panic = \"abort\"\n"));
    }

    #[test]
    fn default_knobs_inject_the_manifest_equal_env_overrides() {
        let env = release_profile_cargo_env(&BuildReleaseSection::default());
        assert_eq!(
            env,
            vec![
                ("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s".to_string()),
                ("CARGO_PROFILE_RELEASE_LTO", "fat".to_string()),
                ("CARGO_PROFILE_RELEASE_STRIP", "symbols".to_string()),
            ]
        );
    }

    #[test]
    fn abort_panic_is_injected_only_when_requested() {
        let release = BuildReleaseSection {
            panic: PanicStrategy::Abort,
            ..BuildReleaseSection::default()
        };
        let env = release_profile_cargo_env(&release);
        assert!(env.contains(&("CARGO_PROFILE_RELEASE_PANIC", "abort".to_string())));
    }
}
