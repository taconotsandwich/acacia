//! Single source of truth for the release cargo profile a game build uses.
//!
//! The engine workspace's `[profile.release]` carries the same size-tuned
//! defaults, so an unconfigured `[build.release]` changes nothing; when a
//! project overrides a knob, the override is injected into the cargo
//! invocation through cargo's `CARGO_PROFILE_RELEASE_*` environment
//! configuration, which merges over the workspace manifest. The generated
//! embedded-host workspace (see `embedded_host`) emits its own `[profile.*]`
//! tables from the same knobs so the two graphs can never drift.

use acacia_project::manifest::BuildReleaseSection;

/// Cargo profile environment overrides for a release build, derived from the
/// project's `[build.release]` knobs. Applied to every release cargo
/// invocation that compiles the game runtime; cargo merges them over the
/// workspace manifest's `[profile.release]`, so default knobs (which equal
/// the manifest values) leave the build byte-identical.
pub(super) fn release_profile_cargo_env(
    release: &BuildReleaseSection,
) -> Vec<(&'static str, String)> {
    vec![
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
        (
            "CARGO_PROFILE_RELEASE_PANIC",
            release.panic.as_cargo_str().to_string(),
        ),
    ]
}

/// Cargo unstable-feature environment flags requested by `[build.release]`.
pub(super) fn release_unstable_cargo_env(
    release: &BuildReleaseSection,
) -> Vec<(&'static str, String)> {
    if release.build_std {
        vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())]
    } else {
        Vec::new()
    }
}

/// The complete `[profile.release]` table for a generated single-crate
/// workspace, rendered from the `[build.release]` knobs and the fixed
/// `codegen-units = 1`. Mirrors the engine workspace's release table.
pub(super) fn release_profile_tables_toml(release: &BuildReleaseSection) -> String {
    let mut toml = String::from("[profile.release]\n");
    toml.push_str(&format!(
        "opt-level = {}\n",
        release.opt_level.as_toml_value()
    ));
    toml.push_str(&format!("lto = {}\n", release.lto.as_toml_value()));
    toml.push_str("codegen-units = 1\n");
    toml.push_str(&format!("strip = \"{}\"\n", release.strip.as_cargo_str()));
    toml.push_str(&format!("panic = \"{}\"\n", release.panic.as_cargo_str()));
    toml
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_project::manifest::{Lto, OptLevel, PanicStrategy, StripMode};

    #[test]
    fn default_knobs_render_the_size_tuned_shipping_profile() {
        let toml = release_profile_tables_toml(&BuildReleaseSection::default());
        assert!(toml.starts_with("[profile.release]\n"));
        assert!(toml.contains("opt-level = \"s\"\n"));
        assert!(toml.contains("lto = \"fat\"\n"));
        assert!(toml.contains("codegen-units = 1\n"));
        assert!(toml.contains("strip = \"symbols\"\n"));
        assert!(toml.contains("panic = \"unwind\"\n"));
        assert!(!toml.contains("[profile.release.package."));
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
        assert!(release_profile_cargo_env(&release)
            .contains(&("CARGO_PROFILE_RELEASE_PANIC", "abort".to_string())));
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
                ("CARGO_PROFILE_RELEASE_PANIC", "unwind".to_string()),
            ]
        );
    }

    #[test]
    fn build_std_emits_only_the_unstable_cargo_env() {
        let mut release = BuildReleaseSection::default();
        assert!(release_unstable_cargo_env(&release).is_empty());

        release.build_std = true;
        assert_eq!(
            release_unstable_cargo_env(&release),
            vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())]
        );
        assert!(!release_profile_tables_toml(&release).contains("build-std"));
    }
}
