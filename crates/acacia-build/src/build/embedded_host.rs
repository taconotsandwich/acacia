//! Release single-plugin embedded host build.
//!
//! Release native plugins are compiled *inside the host's own cargo graph*:
//! the CLI generates a tiny `acacia-runtime-host` crate whose `[[bin]]` is named
//! `acacia-runtime`, depends on the engine `acacia-runtime` library and on the
//! plugin crate as a path dependency, and retains the plugin's ABI entry
//! symbols. One cargo graph means one `acacia-script-rs` instance and shares
//! the engine closure exactly once, while the release
//! profile's fat LTO drops every engine symbol the plugin does not use.
//!
//! This is the only release native-plugin host architecture. Dev/editor builds
//! remain dylib-based so their reload lifecycle stays distinct.

use std::path::{Path, PathBuf};

use acacia_project::manifest::BuildReleaseSection;
use acacia_script_rs::SCRIPTS_MANIFEST_SYMBOL_STR;

use crate::platform::BuildProfile;

use super::{
    cargo_jobs::append_explicit_jobs,
    release_profile::{
        apply_release_rustflags, cargo_uses_host_default_layout, release_build_std_env,
        release_profile_cargo_env, release_profile_tables_toml,
    },
    runtime::{
        build_features_cargo_features, content_compression_cargo_feature,
        remove_runtime_build_receipt, runtime_cargo_features_for_build,
        snapshot_host_runtime_artifact, write_runtime_build_receipt,
    },
    runtime_toolchain::configure_runtime_build_env,
    workspace_root, BuildContext, CliError,
};

/// The single native plugin embedded in a release host cargo graph.
#[derive(Clone, Debug)]
pub(super) struct EmbeddedNativePlugin {
    /// `[native_plugins]` manifest key, also written to the runtime manifest so
    /// the runtime can register the host-image symbols under `@main`.
    pub(super) key: String,
    /// Cargo package name (`[package].name`) of the plugin crate.
    pub(super) package_name: String,
    /// Rust library target name (`[lib].name`) linked into the generated host.
    pub(super) library_name: String,
    /// Absolute path to the plugin crate directory.
    pub(super) crate_dir: PathBuf,
    /// Whether the plugin exports the canonical `_acacia_scripts` manifest.
    pub(super) carries_rust_scripts: bool,
    /// Whether the dedicated-server graph selects the plugin's `server` feature.
    pub(super) server_feature: bool,
}

pub(super) fn plugin_declares_server_feature(manifest: &toml::Value) -> bool {
    manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .is_some_and(|features| features.contains_key("server"))
}

#[derive(Debug, Eq, PartialEq)]
struct EmbeddedHostCargoLayout<'a> {
    cargo_artifact_dir: PathBuf,
    target_args: Option<[&'a str; 2]>,
}

fn embedded_host_cargo_layout<'a>(
    host_target_dir: &Path,
    target_triple: &'a str,
    profile_dir: &str,
    uses_host_default_layout: bool,
) -> EmbeddedHostCargoLayout<'a> {
    if uses_host_default_layout {
        EmbeddedHostCargoLayout {
            cargo_artifact_dir: host_target_dir.join(profile_dir),
            target_args: None,
        }
    } else {
        EmbeddedHostCargoLayout {
            cargo_artifact_dir: host_target_dir.join(target_triple).join(profile_dir),
            target_args: Some(["--target", target_triple]),
        }
    }
}

/// Compile the release runtime and its native plugin in one cargo graph.
pub(super) fn compile_embedded_host_runtime(
    ctx: &mut BuildContext,
    plugin: &EmbeddedNativePlugin,
    shader_library: Option<&Path>,
) -> Result<PathBuf, CliError> {
    let target_triple = ctx.target.rust_target();
    eprintln!(
        "step 9/14: compiling Rust runtime for {} (embedded plugin '{}')...",
        target_triple, plugin.key
    );

    let host_dir = ctx.build_dir.join("runtime-host");
    let mut features =
        runtime_cargo_features_for_build(&ctx.engine_packages, ctx.is_server(), ctx.target);
    features.push("native-plugin-embedded".to_string());
    features.extend(build_features_cargo_features(
        &ctx.manifest.build.features,
        ctx.profile,
    ));
    if let Some(feature) =
        content_compression_cargo_feature(&ctx.manifest.build.release, ctx.profile)
    {
        features.push(feature.to_string());
    }
    generate_embedded_host_crate(
        plugin,
        &host_dir,
        &features,
        &ctx.manifest.build.release,
        ctx.is_server(),
    )?;
    // The generated host is the one graph that carries this CLI's engine crates
    // and the plugin's side by side, so a plugin anchored to another acacia
    // checkout collides here rather than in the plugin's own build.
    super::cargo_graph::validate_release_host_graph(ctx, &host_dir.join("Cargo.toml")).map_err(
        |error| super::native_plugins::explain_engine_checkout(&plugin.crate_dir, error),
    )?;

    let profile_dir = if ctx.profile.cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.profile.cargo_profile()
    };
    let uses_host_default_layout =
        cargo_uses_host_default_layout(true, ctx.profile, &ctx.manifest.build.release);
    let host_target_dir = host_dir.join("target");
    let EmbeddedHostCargoLayout {
        cargo_artifact_dir,
        target_args,
    } = embedded_host_cargo_layout(
        &host_target_dir,
        target_triple,
        profile_dir,
        uses_host_default_layout,
    );

    remove_runtime_build_receipt(&ctx.build_dir)?;

    let mut command = std::process::Command::new("cargo");
    command
        .arg("build")
        .arg("--locked")
        .arg("--manifest-path")
        .arg(host_dir.join("Cargo.toml"))
        .arg("--bin")
        .arg("acacia-runtime");
    if uses_host_default_layout {
        command.env_remove("CARGO_BUILD_TARGET");
    } else {
        command.args(target_args.expect("explicit-target layout must include --target"));
    }
    command
        .arg("--profile")
        .arg(ctx.profile.cargo_profile())
        .arg("--target-dir")
        .arg(&host_target_dir);
    append_explicit_jobs(&mut command);
    command.env_remove("ACACIA_SERVER");
    if ctx.is_server() {
        command.env("ACACIA_SERVER", "1");
    }
    if let Some(shader_library) = shader_library {
        command.env("ACACIA_SHADER_LIBRARY_PATH", shader_library);
    }
    // Keep native host toolchain wiring shared with the ordinary runtime build.
    configure_runtime_build_env(ctx.target, &mut command)?;
    // A project with a native plugin ships this embedded host as its game
    // executable, so it must honor the same build-std knobs as the ordinary
    // runtime. Recompiling std requires an explicit target, which selects the
    // triple-qualified artifact layout above.
    if ctx.profile == BuildProfile::Release {
        for (key, value) in release_profile_cargo_env(&ctx.manifest.build.release) {
            command.env(key, value);
        }
        for (key, value) in release_build_std_env(&ctx.manifest.build.release) {
            command.env(key, value);
        }
        apply_release_rustflags(&ctx.manifest.build.release, target_triple, &mut command);
    }

    let output = command
        .output()
        .map_err(|e| CliError::Other(format!("failed to run embedded host cargo build: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(super::native_plugins::explain_engine_checkout(
            &plugin.crate_dir,
            CliError::Other(format!(
                "embedded host cargo build failed: {}",
                stderr.trim()
            )),
        ));
    }

    let snapshot_dir = ctx.build_dir.join("runtime");
    snapshot_host_runtime_artifact(ctx.target, &cargo_artifact_dir, &snapshot_dir)?;
    let cargo_features = (!features.is_empty()).then(|| features.join(","));
    write_runtime_build_receipt(&ctx.build_dir, "build", cargo_features.as_deref())?;

    eprintln!("  runtime compiled to {}", snapshot_dir.display());
    Ok(snapshot_dir)
}

fn generate_embedded_host_crate(
    plugin: &EmbeddedNativePlugin,
    host_dir: &Path,
    features: &[String],
    release: &BuildReleaseSection,
    server: bool,
) -> Result<(), CliError> {
    let src_dir = host_dir.join("src");
    std::fs::create_dir_all(&src_dir)?;
    let obsolete_bins = src_dir.join("bin");
    if obsolete_bins.is_dir() {
        std::fs::remove_dir_all(obsolete_bins)?;
    }
    let cargo_config_dir = host_dir.join(".cargo");
    std::fs::create_dir_all(&cargo_config_dir)?;

    let acacia_runtime_dir = workspace_root().join("crates").join("acacia-runtime");
    std::fs::write(
        host_dir.join("Cargo.toml"),
        render_host_cargo_toml(&acacia_runtime_dir, plugin, features, release, server),
    )?;
    std::fs::write(
        src_dir.join("main.rs"),
        render_host_main_rs(plugin, features, server),
    )?;
    std::fs::write(host_dir.join("build.rs"), HOST_BUILD_RS)?;
    std::fs::write(cargo_config_dir.join("config.toml"), HOST_CARGO_CONFIG)?;

    // Reuse the engine workspace's dependency pins so the ~400-crate closure is
    // served from sccache rather than cold-resolved: the copied lock fixes every
    // shared crate to the version already compiled for the workspace. The
    // mandatory metadata validation resolves the generated host and plugin
    // into this lock before the subsequent `--locked` build.
    let ws_lock = workspace_root().join("Cargo.lock");
    if ws_lock.is_file() {
        std::fs::copy(&ws_lock, host_dir.join("Cargo.lock"))?;
    }

    Ok(())
}

fn render_host_cargo_toml(
    acacia_runtime_dir: &Path,
    plugin: &EmbeddedNativePlugin,
    features: &[String],
    release: &BuildReleaseSection,
    server: bool,
) -> String {
    let feature_list = features
        .iter()
        .map(|feature| format!("\"{}\"", toml_escape(feature)))
        .collect::<Vec<_>>()
        .join(", ");
    // A non-workspace crate inherits no `[profile.*]` tables, so emit them
    // here — from the same `[build.release]` knobs the ordinary runtime build
    // injects as cargo env overrides (`release_profile` is the single source
    // of truth), so the two graphs can never drift. The size knobs (`lto`,
    // `opt-level`, `strip`) apply to the complete graph without hidden
    // per-package optimization exceptions.
    let profiles = release_profile_tables_toml(release);
    let plugin_dependency = if server && plugin.server_feature {
        format!(
            "{{ path = \"{}\", default-features = false, features = [\"server\"] }}",
            toml_escape(&plugin.crate_dir.display().to_string())
        )
    } else {
        format!(
            "{{ path = \"{}\" }}",
            toml_escape(&plugin.crate_dir.display().to_string())
        )
    };
    format!(
        "# GENERATED by acacia-build (embedded release host).\n\
         # Rewritten on every build; edits are lost.\n\
         [package]\n\
         name = \"acacia-runtime-host\"\n\
         version = \"0.0.0\"\n\
         edition = \"2021\"\n\
         publish = false\n\
         \n\
         # Isolated one-crate workspace: this generated crate lives outside the\n\
         # engine workspace tree and must carry its own [profile.*] tables.\n\
         [workspace]\n\
         \n\
         [[bin]]\n\
         name = \"acacia-runtime\"\n\
         path = \"src/main.rs\"\n\
         \n\
         [dependencies]\n\
         acacia-runtime = {{ path = \"{runtime}\", default-features = false, features = [{features}] }}\n\
         {plugin_dep} = {plugin_dependency}\n\
         \n\
         {profiles}",
        runtime = toml_escape(&acacia_runtime_dir.display().to_string()),
        features = feature_list,
        plugin_dep = plugin.package_name,
        plugin_dependency = plugin_dependency,
        profiles = profiles,
    )
}

fn render_host_main_rs(plugin: &EmbeddedNativePlugin, features: &[String], server: bool) -> String {
    let crate_ident = &plugin.library_name;
    // Mirror the runtime bin's own `main` selection: a window is opened only when
    // the `internal-window` feature is active, which the acacia-window / acacia-ui
    // / acacia-video runtime features pull in transitively.
    let windowed = features.iter().any(|feature| {
        matches!(
            feature.as_str(),
            "internal-window" | "acacia-window" | "acacia-ui" | "acacia-video"
        )
    });
    let main_body = if server {
        SERVER_MAIN
    } else if windowed {
        WINDOWED_MAIN
    } else {
        HEADLESS_MAIN
    };
    format!(
        "// GENERATED by acacia-build (embedded release host).\n\
         // Rewritten on every build; edits are lost.\n\
         \n\
         // Link the embedded plugin's rlib into this bin. The plugin's `#[script]`\n\
         // registrations and ABI exports live there; `extern crate` guarantees\n\
         // the rlib is a linker input so the anchors below resolve.\n\
         extern crate {crate_ident};\n\
         \n\
         // Root the plugin's ABI entry points so fat-LTO + `strip = \"symbols\"`\n\
         // cannot drop them: nothing in the host references them by name, so\n\
         // without a `#[used]` anchor the linker would treat them as dead. The\n\
         // build script then exports these symbols into the dynamic symbol table,\n\
         // where the runtime's boot probe (`main_program_symbol_value`) and the\n\
         // managed `@main` resolver reach them via `dlsym`. Re-declared here with\n\
         // an opaque signature purely to take their addresses; the linker binds\n\
         // by symbol name and never calls through these declarations.\n\
         {anchors}\n\
         \n\
         {main_body}",
        crate_ident = crate_ident,
        anchors = render_plugin_anchors(plugin.carries_rust_scripts),
        main_body = main_body,
    )
}

fn render_plugin_anchors(carries_rust_scripts: bool) -> String {
    if carries_rust_scripts {
        format!(
            "extern \"C\" {{\n\
         \x20   #[link_name = \"{scripts_symbol}\"]\n\
         \x20   fn acacia_scripts_manifest();\n\
         \x20   fn _acacia_manifest();\n\
         }}\n\
         \n\
         #[used]\n\
         static _ACACIA_EMBEDDED_PLUGIN_ANCHORS: [unsafe extern \"C\" fn(); 2] =\n\
         \x20   [acacia_scripts_manifest, _acacia_manifest];",
            scripts_symbol = SCRIPTS_MANIFEST_SYMBOL_STR,
        )
    } else {
        "extern \"C\" {\n\
         \x20   fn _acacia_manifest();\n\
         }\n\
         \n\
         #[used]\n\
         static _ACACIA_EMBEDDED_PLUGIN_ANCHORS: [unsafe extern \"C\" fn(); 1] =\n\
         \x20   [_acacia_manifest];"
            .to_string()
    }
}

const WINDOWED_MAIN: &str = "fn main() {\n\
     \x20   match acacia_runtime::run_native() {\n\
     \x20       Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),\n\
     \x20       Ok(_) => {}\n\
     \x20       Err(err) => {\n\
     \x20           eprintln!(\"acacia runtime failed: {err}\");\n\
     \x20           std::process::exit(1);\n\
     \x20       }\n\
     \x20   }\n\
     }\n";

const HEADLESS_MAIN: &str = "fn main() {\n\
     \x20   acacia_runtime::init_logging();\n\
     \x20   match acacia_runtime::run_headless_once() {\n\
     \x20       Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),\n\
     \x20       Ok(_) => {}\n\
     \x20       Err(error) => {\n\
     \x20           eprintln!(\"acacia runtime failed: {error}\");\n\
     \x20           std::process::exit(1);\n\
     \x20       }\n\
     \x20   }\n\
     }\n";

const SERVER_MAIN: &str = "fn main() {\n\
     \x20   match acacia_runtime::run_server() {\n\
     \x20       Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),\n\
     \x20       Ok(_) => {}\n\
     \x20       Err(error) => {\n\
     \x20           eprintln!(\"acacia dedicated server failed: {error}\");\n\
     \x20           std::process::exit(1);\n\
     \x20       }\n\
     \x20   }\n\
     }\n";

// Mirrors `acacia-runtime/build.rs`: export the embedded plugin's ABI entry
// points from the host binary's dynamic symbol table (macOS export trie / ELF
// dynsym) so the boot probe can `dlsym` them through the main program handle.
// Keyed on the build *target* OS and scoped to the `acacia-runtime` bin.
const HOST_BUILD_RS: &str = "\
// GENERATED by acacia-build (embedded release host).\n\
fn main() {\n\
    println!(\"cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS\");\n\
    match std::env::var(\"CARGO_CFG_TARGET_OS\").as_deref() {\n\
        Ok(\"macos\") => {\n\
            println!(\"cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-export_dynamic\");\n\
        }\n\
        Ok(\"linux\") => {\n\
            println!(\"cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic\");\n\
        }\n\
        Ok(\"windows\") => {\n\
            println!(\"cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-all-symbols\");\n\
        }\n\
        _ => {}\n\
    }\n\
}\n";

// Mirror the workspace `.cargo/config.toml` so the generated crate's build hits
// the same shared sccache as the ordinary runtime build (the workspace build
// already requires sccache on PATH). The Linux target flag is inert on other
// hosts and matches the workspace default.
const HOST_CARGO_CONFIG: &str = "\
# GENERATED by acacia-build (embedded release host).\n\
[build]\n\
rustc-wrapper = \"sccache\"\n\
\n\
[target.x86_64-unknown-linux-gnu]\n\
rustflags = [\"-C\", \"link-arg=-fuse-ld=mold\"]\n";

/// Escape a value for a TOML basic (double-quoted) string. Paths on the host
/// targets this route serves contain neither backslashes nor quotes, but escape
/// defensively so an unusual project directory can never corrupt the manifest.
fn toml_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin() -> EmbeddedNativePlugin {
        EmbeddedNativePlugin {
            key: "ticker".to_string(),
            package_name: "ticker-package".to_string(),
            library_name: "ticker_runtime".to_string(),
            crate_dir: PathBuf::from("/tmp/ticker"),
            carries_rust_scripts: true,
            server_feature: true,
        }
    }

    #[test]
    fn embedded_host_layout_tracks_the_build_std_target_requirement() {
        let host_target_dir = Path::new("/project/build/runtime-host/target");
        let target_triple = "aarch64-apple-darwin";
        let release = BuildReleaseSection::default();
        let uses_host_default_layout =
            cargo_uses_host_default_layout(true, BuildProfile::Release, &release);
        let layout = embedded_host_cargo_layout(
            host_target_dir,
            target_triple,
            "release",
            uses_host_default_layout,
        );

        assert!(uses_host_default_layout);
        assert_eq!(layout.cargo_artifact_dir, host_target_dir.join("release"));
        assert_eq!(layout.target_args, None);

        let release = BuildReleaseSection {
            build_std: true,
            ..BuildReleaseSection::default()
        };
        let uses_host_default_layout =
            cargo_uses_host_default_layout(true, BuildProfile::Release, &release);
        let layout = embedded_host_cargo_layout(
            host_target_dir,
            target_triple,
            "release",
            uses_host_default_layout,
        );

        assert!(!uses_host_default_layout);
        assert_eq!(
            layout.cargo_artifact_dir,
            host_target_dir.join(target_triple).join("release")
        );
        assert_eq!(layout.target_args, Some(["--target", target_triple]));
    }

    #[test]
    fn windowed_main_calls_run_native() {
        let rs = render_host_main_rs(&plugin(), &["acacia-window".to_string()], false);
        assert!(rs.contains("extern crate ticker_runtime;"));
        assert!(rs.contains("run_native()"));
        assert!(!rs.contains("run_headless_once()"));
        assert!(rs.contains("static _ACACIA_EMBEDDED_PLUGIN_ANCHORS"));
    }

    #[test]
    fn headless_main_calls_run_headless_once() {
        let rs = render_host_main_rs(&plugin(), &["acacia-core".to_string()], false);
        assert!(rs.contains("run_headless_once()"));
        assert!(!rs.contains("run_native()"));
    }

    #[test]
    fn server_main_runs_the_dedicated_server_loop() {
        let rs = render_host_main_rs(&plugin(), &["server".to_string()], true);
        assert!(rs.contains("run_server()"));
        assert!(!rs.contains("run_headless_once()"));
        assert!(!rs.contains("run_native()"));
    }

    #[test]
    fn cargo_toml_pins_plugin_and_runtime_paths() {
        let toml = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &plugin(),
            &["acacia-core".to_string(), "scripting-rs".to_string()],
            &BuildReleaseSection::default(),
            false,
        );
        assert!(toml.contains("name = \"acacia-runtime\""));
        assert!(toml.contains("path = \"/engine/crates/acacia-runtime\""));
        assert!(toml.contains("ticker-package = { path = \"/tmp/ticker\" }"));
        assert!(!toml.contains("acacia-script-rs ="));
        assert!(toml.contains("\"scripting-rs\""));
        assert!(toml.contains("[profile.release]"));
        assert!(!toml.contains("[profile.dist]"));
    }

    /// The host graph's profile tables are the `release_profile` emission for
    /// the same knobs — verbatim, for default and overridden configs alike —
    /// so the generated workspace can never drift from the main graph.
    #[test]
    fn host_profiles_are_the_shared_emission_for_the_same_config() {
        use acacia_project::manifest::{Lto, OptLevel, StripMode};

        let overridden = BuildReleaseSection {
            opt_level: OptLevel::O3,
            lto: Lto::Thin,
            strip: StripMode::None,
            ..BuildReleaseSection::default()
        };
        for release in [BuildReleaseSection::default(), overridden] {
            let toml = render_host_cargo_toml(
                Path::new("/engine/crates/acacia-runtime"),
                &plugin(),
                &["acacia-core".to_string()],
                &release,
                false,
            );
            assert!(
                toml.ends_with(&release_profile_tables_toml(&release)),
                "host manifest must end with the shared profile emission:\n{toml}"
            );
        }
    }

    /// For default knobs, the generated host `[profile.release]` (including
    /// the hot-path package pins) is value-identical to the engine workspace's
    /// own `[profile.release]`, so the embedded graph and an ordinary workspace
    /// build resolve the same profile.
    #[test]
    fn default_host_profiles_match_the_engine_workspace_release_profile() {
        let host = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &plugin(),
            &["acacia-core".to_string()],
            &BuildReleaseSection::default(),
            false,
        );
        let host: toml::Value = toml::from_str(&host).expect("generated manifest parses");
        let workspace_raw = std::fs::read_to_string(workspace_root().join("Cargo.toml"))
            .expect("engine workspace Cargo.toml is readable");
        let workspace: toml::Value =
            toml::from_str(&workspace_raw).expect("engine workspace Cargo.toml parses");
        let release_table = |manifest: &toml::Value| {
            manifest
                .get("profile")
                .and_then(|profile| profile.get("release"))
                .cloned()
                .expect("[profile.release] present")
        };
        assert_eq!(release_table(&host), release_table(&workspace));
    }

    #[test]
    fn server_plugin_dependency_is_exact() {
        let toml = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &plugin(),
            &["server".to_string()],
            &BuildReleaseSection::default(),
            true,
        );
        assert!(toml.contains(
            "ticker-package = { path = \"/tmp/ticker\", default-features = false, features = [\"server\"] }"
        ));
    }

    #[test]
    fn non_script_plugin_has_only_the_manifest_anchor() {
        let mut plugin = plugin();
        plugin.carries_rust_scripts = false;
        let rs = render_host_main_rs(&plugin, &["acacia-core".to_string()], false);
        assert!(rs.contains("_ACACIA_EMBEDDED_PLUGIN_ANCHORS"));
        assert!(!rs.contains(acacia_script_rs::SCRIPTS_MANIFEST_SYMBOL_STR));
    }
}
