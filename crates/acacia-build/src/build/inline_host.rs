//! Release single-plugin inline host build.
//!
//! The default `use_static` path (see `step_build_native_plugins`) compiles a
//! native plugin as a standalone `staticlib` and force-loads the whole archive
//! into the host executable. A Rust-script plugin drags its own compiled copy of
//! the shared engine crates (acacia-core / acacia-dylib / acacia-script-rs and
//! their dependency closure) into that archive, and force-loading it links a
//! second, un-deduplicated copy alongside the runtime's own — measured at
//! +4.35 MB for a one-script plugin.
//!
//! This module instead compiles the plugin *inside the host's own cargo graph*:
//! the CLI generates a tiny `acacia-runtime-host` crate whose `[[bin]]` is named
//! `acacia-runtime`, depends on the engine `acacia-runtime` library and on the
//! plugin crate (a path dependency), and force-retains the plugin's ABI entry
//! symbols. One cargo graph means one `acacia-script-rs` instance (feature
//! unification turns its `authoring` producer machinery on, which is exactly the
//! plugin's own configuration) so the `linkme` registration slice is declared
//! exactly once — the duplicate-slice abort the two-graph static path guards
//! against is impossible by construction — and the release profile's fat LTO
//! drops every engine symbol the plugin does not actually use.
//!
//! Only the host-target, single-Rust-script-plugin release client path is
//! rerouted here. Cross-compiles, dedicated servers, multi-plugin builds, the
//! dev dylib path, and non-script plugins keep the proven `staticlib` route.

use std::path::{Path, PathBuf};

use acacia_project::manifest::BuildReleaseSection;

use crate::platform::BuildProfile;

use super::{
    cargo_jobs::append_explicit_jobs,
    release_profile::{release_profile_cargo_env, release_profile_tables_toml},
    runtime::{
        build_features_cargo_features, content_compression_cargo_feature,
        remove_runtime_build_receipt, runtime_cargo_features_for_build,
        snapshot_host_runtime_artifact, write_runtime_build_receipt,
    },
    runtime_toolchain::configure_runtime_build_env,
    workspace_root, BuildContext, CliError,
};

/// The single native Rust-script plugin selected for the inline-graph host
/// build (release profile, host client, exactly one plugin that depends on
/// `acacia-script-rs`). Recorded by `step_build_native_plugins`; consumed by
/// `step_compile_runtime`, which reroutes to [`compile_inline_host_runtime`]
/// when it is `Some`.
#[derive(Clone, Debug)]
pub(super) struct InlineStaticPlugin {
    /// `[native_plugins]` manifest key. Also written to
    /// `RuntimeManifest::static_native_plugins`, so the runtime probes the host
    /// image for this plugin's `_acacia_scripts_v1` at boot exactly as it does
    /// for a force-loaded staticlib.
    pub(super) key: String,
    /// Cargo package name (`[package].name`) of the plugin crate.
    pub(super) package_name: String,
    /// Rust library target name (`[lib].name`) linked into the generated host.
    pub(super) library_name: String,
    /// Absolute path to the plugin crate directory.
    pub(super) crate_dir: PathBuf,
}

/// A native plugin qualifies for the inline host route when its manifest lists
/// `acacia-script-rs` as a dependency: only Rust-script plugins carry the
/// `_acacia_scripts_v1` payload this path is designed to shrink. A pure-FFI
/// (C#-behavior) plugin keeps the staticlib route, whose force-retained
/// `_acacia_manifest` anchor is the proven vehicle for its exports.
pub(super) fn plugin_declares_rust_scripts(manifest: &toml::Value) -> bool {
    manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .is_some_and(|deps| deps.contains_key("acacia-script-rs"))
}

/// Compile the runtime for a host client release build that inlines a
/// single Rust-script plugin. Generates the `acacia-runtime-host` crate, builds
/// its `acacia-runtime` bin, and snapshots it to `build/<..>/runtime/` so
/// `step_link` finds it exactly where the ordinary host build leaves it.
pub(super) fn compile_inline_host_runtime(
    ctx: &BuildContext,
    plugin: &InlineStaticPlugin,
    shader_library: Option<&Path>,
) -> Result<PathBuf, CliError> {
    let target_triple = ctx.target.rust_target();
    eprintln!(
        "step 12/14: compiling Rust runtime for {} (inline plugin '{}')...",
        target_triple, plugin.key
    );

    let host_dir = ctx.build_dir.join("runtime-host");
    // The inline route is client-only, so resolve the client feature set.
    let mut features = runtime_cargo_features_for_build(&ctx.engine_packages, false, ctx.target);
    features.extend(build_features_cargo_features(
        &ctx.manifest.build.features,
        ctx.profile,
    ));
    if let Some(feature) =
        content_compression_cargo_feature(&ctx.manifest.build.release, ctx.profile)
    {
        features.push(feature.to_string());
    }
    generate_inline_host_crate(plugin, &host_dir, &features, &ctx.manifest.build.release)?;

    let profile_dir = if ctx.profile.cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.profile.cargo_profile()
    };
    // The generated crate is its own single-crate workspace and is built without
    // `--target`, so cargo uses the host-default layout: the bin lands directly
    // under `<target-dir>/<profile>/` with no triple subdirectory.
    let host_target_dir = host_dir.join("target");
    let cargo_artifact_dir = host_target_dir.join(profile_dir);

    remove_runtime_build_receipt(&ctx.build_dir)?;

    let mut command = std::process::Command::new("cargo");
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(host_dir.join("Cargo.toml"))
        .arg("--bin")
        .arg("acacia-runtime")
        .arg("--profile")
        .arg(ctx.profile.cargo_profile())
        .arg("--target-dir")
        .arg(&host_target_dir);
    append_explicit_jobs(&mut command);
    if let Some(shader_library) = shader_library {
        command.env("ACACIA_SHADER_LIBRARY_PATH", shader_library);
    }
    // Host client builds only: `configure_runtime_build_env` is a no-op for the
    // native host, but call it so any future host-side toolchain wiring is shared
    // with the ordinary runtime build.
    configure_runtime_build_env(ctx.target, &mut command)?;
    // Same `[build.release]` knob injection as the ordinary runtime build, so
    // the inline graph and the workspace graph resolve identical release
    // profiles for the same project config.
    if ctx.profile == BuildProfile::Release {
        for (key, value) in release_profile_cargo_env(&ctx.manifest.build.release) {
            command.env(key, value);
        }
    }

    let output = command
        .output()
        .map_err(|e| CliError::Other(format!("failed to run inline host cargo build: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "inline host cargo build failed: {}",
            stderr.trim()
        )));
    }

    let snapshot_dir = ctx.build_dir.join("runtime");
    snapshot_host_runtime_artifact(ctx.target, &cargo_artifact_dir, &snapshot_dir)?;
    let cargo_features = (!features.is_empty()).then(|| features.join(","));
    write_runtime_build_receipt(&ctx.build_dir, "build", cargo_features.as_deref())?;

    eprintln!("  runtime compiled to {}", snapshot_dir.display());
    Ok(snapshot_dir)
}

fn generate_inline_host_crate(
    plugin: &InlineStaticPlugin,
    host_dir: &Path,
    features: &[String],
    release: &BuildReleaseSection,
) -> Result<(), CliError> {
    let src_dir = host_dir.join("src");
    std::fs::create_dir_all(&src_dir)?;
    let cargo_config_dir = host_dir.join(".cargo");
    std::fs::create_dir_all(&cargo_config_dir)?;

    let acacia_runtime_dir = workspace_root().join("crates").join("acacia-runtime");

    std::fs::write(
        host_dir.join("Cargo.toml"),
        render_host_cargo_toml(&acacia_runtime_dir, plugin, features, release),
    )?;
    std::fs::write(
        src_dir.join("main.rs"),
        render_host_main_rs(plugin, features),
    )?;
    std::fs::write(host_dir.join("build.rs"), HOST_BUILD_RS)?;
    std::fs::write(cargo_config_dir.join("config.toml"), HOST_CARGO_CONFIG)?;

    // Reuse the engine workspace's dependency pins so the ~400-crate closure is
    // served from sccache rather than cold-resolved: the copied lock fixes every
    // shared crate to the version already compiled for the workspace, and the
    // un-`--locked` build only appends this crate plus the plugin (both path
    // deps) without disturbing those pins.
    let ws_lock = workspace_root().join("Cargo.lock");
    if ws_lock.is_file() {
        std::fs::copy(&ws_lock, host_dir.join("Cargo.lock"))?;
    }

    Ok(())
}

fn render_host_cargo_toml(
    acacia_runtime_dir: &Path,
    plugin: &InlineStaticPlugin,
    features: &[String],
    release: &BuildReleaseSection,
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
    // `opt-level`, `strip`) are what shrink the binary, while the per-crate
    // `opt-level = 3` hot-path pins keep render/physics/ECS at full speed and
    // let those crates' object cache hit against the ordinary workspace build
    // (cargo only *warns* about pins whose package is absent from this graph).
    let profiles = release_profile_tables_toml(release);
    format!(
        "# GENERATED by acacia-build (inline single-plugin release host).\n\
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
         {plugin_dep} = {{ path = \"{plugin_dir}\" }}\n\
         \n\
         {profiles}",
        runtime = toml_escape(&acacia_runtime_dir.display().to_string()),
        features = feature_list,
        plugin_dep = plugin.package_name,
        plugin_dir = toml_escape(&plugin.crate_dir.display().to_string()),
        profiles = profiles,
    )
}

fn render_host_main_rs(plugin: &InlineStaticPlugin, features: &[String]) -> String {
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
    let main_body = if windowed {
        WINDOWED_MAIN
    } else {
        HEADLESS_MAIN
    };
    format!(
        "// GENERATED by acacia-build (inline single-plugin release host).\n\
         // Rewritten on every build; edits are lost.\n\
         \n\
         // Link the inlined plugin's rlib into this bin. The plugin's `#[script]`\n\
         // registrations and its `_acacia_scripts_v1` / `_acacia_manifest` ABI\n\
         // exports live there; `extern crate` guarantees the rlib is a linker\n\
         // input so the anchors below resolve.\n\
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
         extern \"C\" {{\n\
         \x20   fn _acacia_scripts_v1();\n\
         \x20   fn _acacia_manifest();\n\
         }}\n\
         \n\
         #[used]\n\
         static _ACACIA_INLINE_PLUGIN_ANCHORS: [unsafe extern \"C\" fn(); 2] =\n\
         \x20   [_acacia_scripts_v1, _acacia_manifest];\n\
         \n\
         {main_body}",
        crate_ident = crate_ident,
        main_body = main_body,
    )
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

// Mirrors `acacia-runtime/build.rs`: export the inlined plugin's ABI entry
// points from the host binary's dynamic symbol table (macOS export trie / ELF
// dynsym) so the boot probe can `dlsym` them through the main program handle.
// Keyed on the build *target* OS and scoped to the `acacia-runtime` bin.
const HOST_BUILD_RS: &str = "\
// GENERATED by acacia-build (inline single-plugin release host).\n\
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
# GENERATED by acacia-build (inline single-plugin release host).\n\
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

    fn plugin() -> InlineStaticPlugin {
        InlineStaticPlugin {
            key: "ticker".to_string(),
            package_name: "ticker-package".to_string(),
            library_name: "ticker_runtime".to_string(),
            crate_dir: PathBuf::from("/tmp/ticker"),
        }
    }

    #[test]
    fn detects_rust_script_plugin_by_dependency() {
        let with =
            toml::from_str::<toml::Value>("[dependencies]\nacacia-script-rs = { path = \"x\" }\n")
                .unwrap();
        let without =
            toml::from_str::<toml::Value>("[dependencies]\nacacia-dylib = { path = \"x\" }\n")
                .unwrap();
        assert!(plugin_declares_rust_scripts(&with));
        assert!(!plugin_declares_rust_scripts(&without));
    }

    #[test]
    fn windowed_main_calls_run_native() {
        let rs = render_host_main_rs(&plugin(), &["acacia-window".to_string()]);
        assert!(rs.contains("extern crate ticker_runtime;"));
        assert!(rs.contains("run_native()"));
        assert!(!rs.contains("run_headless_once()"));
        assert!(rs.contains("static _ACACIA_INLINE_PLUGIN_ANCHORS"));
    }

    #[test]
    fn headless_main_calls_run_headless_once() {
        let rs = render_host_main_rs(&plugin(), &["acacia-core".to_string()]);
        assert!(rs.contains("run_headless_once()"));
        assert!(!rs.contains("run_native()"));
    }

    #[test]
    fn cargo_toml_pins_plugin_and_runtime_paths() {
        let toml = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &plugin(),
            &["acacia-core".to_string(), "scripting-rs".to_string()],
            &BuildReleaseSection::default(),
        );
        assert!(toml.contains("name = \"acacia-runtime\""));
        assert!(toml.contains("path = \"/engine/crates/acacia-runtime\""));
        assert!(toml.contains("ticker-package = { path = \"/tmp/ticker\" }"));
        assert!(toml.contains("\"scripting-rs\""));
        assert!(toml.contains("[profile.release]"));
        assert!(!toml.contains("[profile.dist]"));
    }

    /// The host graph's profile tables are the `release_profile` emission for
    /// the same knobs — verbatim, for default and overridden configs alike —
    /// so the generated workspace can never drift from the main graph.
    #[test]
    fn host_profiles_are_the_shared_emission_for_the_same_config() {
        use acacia_project::manifest::{Lto, OptLevel, PanicStrategy, StripMode};

        let overridden = BuildReleaseSection {
            opt_level: OptLevel::O3,
            lto: Lto::Thin,
            strip: StripMode::None,
            panic: PanicStrategy::Abort,
            ..BuildReleaseSection::default()
        };
        for release in [BuildReleaseSection::default(), overridden] {
            let toml = render_host_cargo_toml(
                Path::new("/engine/crates/acacia-runtime"),
                &plugin(),
                &["acacia-core".to_string()],
                &release,
            );
            assert!(
                toml.ends_with(&release_profile_tables_toml(&release)),
                "host manifest must end with the shared profile emission:\n{toml}"
            );
        }
    }

    /// For default knobs, the generated host `[profile.release]` (including
    /// the hot-path package pins) is value-identical to the engine workspace's
    /// own `[profile.release]`, so the inline graph and an ordinary workspace
    /// build resolve the same profile.
    #[test]
    fn default_host_profiles_match_the_engine_workspace_release_profile() {
        let host = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &plugin(),
            &["acacia-core".to_string()],
            &BuildReleaseSection::default(),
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
}
