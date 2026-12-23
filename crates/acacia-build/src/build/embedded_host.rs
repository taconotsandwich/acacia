//! Compile native scripts and extensions in the runtime host graph.
//!
//! Release native plugins are compiled *inside the host's own cargo graph*:
//! the CLI generates a tiny `acacia-runtime-host` crate whose `[[bin]]` is named
//! `acacia-runtime`, depends on the engine `acacia-runtime` library and on the
//! plugin crate as a path dependency, and retains the plugin's ABI entry
//! symbols. One cargo graph means one `acacia-script-rs` instance and shares
//! the engine closure exactly once, while the release
//! profile's thin LTO drops every engine symbol the plugin does not use.
//!
//! Rust scripts use this graph in development and release game builds. The
//! editor runs its separately generated project Play executable.

use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;

use crate::platform::{BuildProfile, TargetPlatform};

use super::{
    BuildContext, BuildError,
    cargo_jobs::apply_cargo_build_settings,
    content_groups::content_compression_cargo_features,
    node_capabilities::{PackedNodeCapabilities, node_reference_cargo_feature},
    release_profile::{apply_runtime_build_config, cargo_uses_host_default_layout},
    runtime::{
        DylibPluginMode, build_features_cargo_features, graphics_backend_cargo_feature, remove_runtime_build_receipt,
        runtime_cargo_features_for_build, runtime_cargo_subcommand, runtime_cargo_target_args,
        runtime_uses_host_target, snapshot_host_runtime_artifact, write_runtime_build_receipt,
    },
    runtime_toolchain::configure_runtime_build_env,
};

/// A native plugin linked into the runtime host cargo graph.
#[derive(Clone, Debug)]
pub(super) struct EmbeddedNativePlugin {
    /// `[native_plugins]` manifest key, also written to the runtime manifest so
    /// the runtime can register the host-image symbols under `@main`.
    pub(super) key: String,
    /// Cargo package name (`[package].name`) of the plugin crate.
    pub(super) package_name: String,
    /// Absolute path to the plugin crate directory.
    pub(super) crate_dir: PathBuf,
    /// The build's engine source, spelled as the plugin's workspace spells it.
    pub(super) engine_root: PathBuf,
    /// Whether the dedicated-server graph selects the plugin's `server` feature.
    pub(super) server_feature: bool,
    pub(super) tests_feature: bool,
    pub(super) features: acacia_project::native_plugin_features::NativePluginFeatures,
}

#[path = "embedded_host/entry.rs"]
mod entry;

#[path = "embedded_host/testing.rs"]
mod testing;

/// The engine source root as the host that links `plugins` names it: Cargo
/// takes two spellings of one path for two engines, so a host follows its
/// plugins' spelling.
pub(super) fn host_engine_root<'a>(ctx: &'a BuildContext, plugins: &'a [EmbeddedNativePlugin]) -> &'a Path {
    plugins
        .first()
        .map_or(&ctx.engine_source_root, |plugin| &plugin.engine_root)
}

pub(super) fn plugin_declares_server_feature(manifest: &toml::Value) -> bool {
    manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .is_some_and(|features| features.contains_key("server"))
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct EmbeddedHostCargoLayout<'a> {
    pub(super) cargo_artifact_dir: PathBuf,
    pub(super) target_args: Option<[&'a str; 2]>,
}

pub(super) fn embedded_host_cargo_layout<'a>(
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

/// Compile the std runtime and its linked native plugins in one cargo graph.
pub(super) fn compile_embedded_host_runtime(
    ctx: &mut BuildContext,
    plugins: &[EmbeddedNativePlugin],
    shader_library: Option<&Path>,
    node_capabilities: &PackedNodeCapabilities,
) -> Result<PathBuf, BuildError> {
    if ctx.target == TargetPlatform::Bare {
        return Err(BuildError::BareHostUnsupported);
    }
    let target_triple = ctx.rust_target();
    eprintln!(
        "  target: {target_triple} (linked plugins: {})",
        plugins
            .iter()
            .map(|plugin| plugin.key.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );

    let host_dir = ctx.paths.runtime_host_dir();
    let features = generate_checked_host(ctx, &host_dir, plugins, node_capabilities)?;
    compile_checked_host(ctx, &host_dir, &features, plugins, shader_library)
}

/// Write the generated host crate into `host_dir` and hold its dependency
/// graph to the build's policy; returns the host's runtime features. The
/// features select the plugin mode the graph check admits.
pub(super) fn generate_checked_host(
    ctx: &BuildContext,
    host_dir: &Path,
    plugins: &[EmbeddedNativePlugin],
    node_capabilities: &PackedNodeCapabilities,
) -> Result<Vec<String>, BuildError> {
    let features = write_host_crate(ctx, host_dir, plugins, node_capabilities)?;
    // The generated host is the one graph that carries this CLI's engine crates
    // and the plugin's side by side, so a plugin anchored to another acacia
    // checkout collides here rather than in the plugin's own build.
    super::cargo_graph::validate_generated_host_graph(ctx, &host_dir.join("Cargo.toml"))
        .map_err(|error| explain_host_error(&ctx.engine_source_root, plugins, error))?;
    Ok(features)
}

/// Write the host crate of `ctx`'s build into `host_dir`, on the
/// `acacia-runtime` crate and `Cargo.lock` of the build's engine source;
/// returns the host's runtime features.
fn write_host_crate(
    ctx: &BuildContext,
    host_dir: &Path,
    plugins: &[EmbeddedNativePlugin],
    node_capabilities: &PackedNodeCapabilities,
) -> Result<Vec<String>, BuildError> {
    let mut features = runtime_cargo_features_for_build(&ctx.engine_packages, ctx.role, ctx.target);
    if !plugins.is_empty() {
        features.push("native-plugin-embedded".to_string());
    }
    features.extend(
        DylibPluginMode::for_build(ctx)
            .cargo_features()
            .iter()
            .map(|feature| (*feature).to_string()),
    );
    if ctx.test_host == Some(super::context::TestBuildHost::Player) {
        features.push("project-tests".to_owned());
        if ctx.target != TargetPlatform::Web {
            features.push("scripting-rs".to_owned());
        }
    }
    features.extend(build_features_cargo_features(
        &ctx.manifest.build.features,
        ctx.profile,
        ctx.target,
    ));
    features.extend(graphics_backend_cargo_feature(ctx.target, ctx.manifest.project.kind).map(str::to_string));
    if ctx.uses_audio_worklet() {
        features.push("audio-web-worklet".to_string());
    }
    if let Some(feature) = node_reference_cargo_feature(ctx.manifest.build.features.node_references, node_capabilities)?
    {
        features.push(feature);
    }
    features.extend(content_compression_cargo_features(ctx)?);
    generate_embedded_host_crate(
        &HostCrate {
            engine_root: host_engine_root(ctx, plugins),
            plugins,
            features: &features,
            profiles: &acacia_project::cargo_workspace::profiles_toml(&ctx.project_dir)?,
            role: ctx.role,
            target: ctx.target,
            project_kind: ctx.manifest.project.kind,
        },
        host_dir,
    )?;
    Ok(features)
}

/// Compile the host `generate_checked_host` wrote and checked, and snapshot
/// its runtime artifact.
fn compile_checked_host(
    ctx: &BuildContext,
    host_dir: &Path,
    features: &[String],
    plugins: &[EmbeddedNativePlugin],
    shader_library: Option<&Path>,
) -> Result<PathBuf, BuildError> {
    let target_triple = ctx.rust_target();
    let profile_dir = if ctx.runtime_cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.runtime_cargo_profile()
    };
    let uses_host_default_layout = cargo_uses_host_default_layout(
        runtime_uses_host_target(ctx.target, ctx.role),
        ctx.profile,
        &ctx.manifest.build.release,
    );
    let host_target_dir = super::runtime_cache::engine_source_cache(&host_dir.join("target"), &ctx.engine_source_root)?;
    let EmbeddedHostCargoLayout {
        cargo_artifact_dir,
        target_args: _,
    } = embedded_host_cargo_layout(&host_target_dir, target_triple, profile_dir, uses_host_default_layout);

    remove_runtime_build_receipt(ctx.paths.product_dir())?;

    let mut command = host_command(
        ctx,
        &ctx.engine_source_root,
        host_dir,
        &host_target_dir,
        uses_host_default_layout,
        shader_library,
    )?;

    let _build_directory = super::runtime_cache::configure_shared_host_build(
        ctx,
        host_dir,
        (!uses_host_default_layout).then_some(target_triple),
        &mut command,
    )?;
    let output = ctx.run_command(&mut command, "embedded host cargo build")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let note = duplicate_export_note(&stderr, plugins);
        return Err(explain_host_error(
            &ctx.engine_source_root,
            plugins,
            crate::error::HostBuildError::EmbeddedHostCargoBuildNonZeroExit {
                status: output.status,
                stderr: stderr.into_owned(),
                note,
            }
            .into(),
        ));
    }

    let snapshot_dir = ctx.paths.runtime_dir();
    snapshot_host_runtime_artifact(ctx.target, &cargo_artifact_dir, &snapshot_dir)?;
    let cargo_features = (!features.is_empty()).then(|| features.join(","));
    write_runtime_build_receipt(
        ctx,
        "acacia-runtime",
        runtime_cargo_subcommand(ctx.target)?,
        cargo_features.as_deref(),
    )?;

    eprintln!("  runtime compiled to {}", snapshot_dir.display());
    Ok(snapshot_dir)
}

/// Plugin exports stay public under their own names, so two plugins that export
/// the same function can't link into one executable. The linker names the symbol
/// but not this cause.
fn duplicate_export_note(stderr: &str, plugins: &[EmbeddedNativePlugin]) -> String {
    let duplicate = ["multiple definition of", "duplicate symbol"]
        .iter()
        .any(|complaint| stderr.contains(complaint));
    if !duplicate || plugins.len() < 2 {
        return String::new();
    }
    let keys = plugins
        .iter()
        .map(|plugin| plugin.key.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "\n\nThe native plugins linked into this executable ({keys}) may export the same \
         function name. Exports stay public by name, so each plugin needs its own: rename \
         the function the linker error above names in one of them."
    )
}

fn explain_host_error(engine_root: &Path, plugins: &[EmbeddedNativePlugin], error: BuildError) -> BuildError {
    match plugins.first() {
        Some(plugin) => super::native_plugins::explain_engine_checkout(engine_root, &plugin.crate_dir, error),
        None => error,
    }
}

/// What the generated host crate is rendered from.
struct HostCrate<'a> {
    /// The engine source whose `acacia-runtime` and `Cargo.lock` the host uses.
    engine_root: &'a Path,
    plugins: &'a [EmbeddedNativePlugin],
    features: &'a [String],
    profiles: &'a str,
    role: RuntimeRole,
    target: TargetPlatform,
    project_kind: acacia_project::manifest::ProjectKind,
}

fn generate_embedded_host_crate(host: &HostCrate<'_>, host_dir: &Path) -> Result<(), BuildError> {
    let HostCrate {
        engine_root,
        plugins,
        features,
        profiles,
        role,
        target,
        project_kind,
    } = *host;
    let src_dir = host_dir.join("src");
    std::fs::create_dir_all(&src_dir)?;
    let cargo_config_dir = host_dir.join(".cargo");
    std::fs::create_dir_all(&cargo_config_dir)?;

    let acacia_runtime_dir = engine_root.join("crates").join("acacia-runtime");
    std::fs::write(
        host_dir.join("Cargo.toml"),
        render_host_cargo_toml(&acacia_runtime_dir, plugins, features, profiles, role, target),
    )?;
    std::fs::write(
        src_dir.join(entry::source_name(target)),
        render_host_main_rs(plugins, features, role, target),
    )?;
    std::fs::write(host_dir.join("build.rs"), render_host_build_rs(features, project_kind))?;
    std::fs::write(cargo_config_dir.join("config.toml"), HOST_CARGO_CONFIG)?;

    // Reuse the engine workspace's dependency pins so the ~400-crate closure
    // resolves to versions already built for the workspace rather than being
    // re-resolved from scratch: the copied lock fixes every shared crate. The
    // mandatory metadata validation resolves the generated host and plugin
    // into this lock before the subsequent `--locked` build.
    copy_workspace_cargo_lock(engine_root, host_dir)?;

    Ok(())
}

fn render_host_cargo_toml(
    acacia_runtime_dir: &Path,
    plugins: &[EmbeddedNativePlugin],
    features: &[String],
    profiles: &str,
    role: RuntimeRole,
    target: TargetPlatform,
) -> String {
    let tests = features.iter().any(|feature| feature == "project-tests");
    let test_dependencies = testing::dependencies(acacia_runtime_dir, features, target);
    let target_section = entry::cargo_target(target);
    let feature_list = features
        .iter()
        .map(|feature| format!("\"{}\"", toml_escape(feature)))
        .collect::<Vec<_>>()
        .join(", ");
    let plugin_dependencies = plugins
        .iter()
        .enumerate()
        .map(|(index, plugin)| {
            let mut dependency = plugin
                .features
                .selected(role.is_server() && plugin.server_feature, tests && plugin.tests_feature)
                .dependency_fields();
            dependency.insert("path".into(), plugin.crate_dir.display().to_string().into());
            dependency.insert("package".into(), plugin.package_name.clone().into());
            format!("project_plugin_{index} = {}\n", toml::Value::Table(dependency))
        })
        .collect::<String>();
    format!(
        "# GENERATED by acacia-build (embedded release host).\n\
         # Rewritten on every build; edits are lost.\n\
         [package]\n\
         name = \"acacia-runtime-host\"\n\
         version = \"0.0.0\"\n\
         edition = \"2021\"\n\
         publish = false\n\
         autobins = false\n\
         \n\
         # Profiles are copied from the project root Cargo.toml.\n\
         [workspace]\n\
         \n\
         {target_section}\n\
         \n\
         [dependencies]\n\
         acacia-runtime = {{ path = \"{runtime}\", default-features = false, features = [{features}] }}\n\
         {plugin_dependencies}\n\
         {test_dependencies}\n\
         \n\
         {profiles}",
        runtime = toml_escape(&acacia_runtime_dir.display().to_string()),
        features = feature_list,
        plugin_dependencies = plugin_dependencies,
        profiles = profiles,
    )
}

fn render_host_main_rs(
    plugins: &[EmbeddedNativePlugin],
    features: &[String],
    role: RuntimeRole,
    target: TargetPlatform,
) -> String {
    let plugin_links = (0..plugins.len())
        .map(|index| format!("extern crate project_plugin_{index};\n"))
        .collect::<String>();
    // Mirror the runtime bin's own `main` selection: a window is opened only when
    // the `internal-window` feature is active, which the acacia-window / acacia-ui
    // / acacia-video runtime features pull in transitively.
    let windowed = features.iter().any(|feature| {
        matches!(
            feature.as_str(),
            "internal-window" | "acacia-window" | "acacia-ui" | "acacia-video"
        )
    });
    let main_body = if features.iter().any(|feature| feature == "project-tests") {
        entry::test_main(target)
    } else if entry::is_library(target) {
        "pub use acacia_runtime::*;\n"
    } else if role.is_server() {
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
         // Link the embedded plugin's rlib into this bin: `extern crate` is what\n\
         // makes it a linker input. Its `#[script]` and `#[data]` registrations\n\
         // are `#[used]` records in linker sections, which survive fat LTO and\n\
         // `strip = \"symbols\"` on their own, and boot walks them straight out of\n\
         // this binary's graph. Nothing here resolves a plugin symbol by name.\n\
         {plugin_links}\n\
         \n\
         {main_body}",
        plugin_links = plugin_links,
        main_body = main_body,
    )
}

const WINDOWED_MAIN: &str = "fn main() {\n\
     \x20   match run() {\n\
     \x20       Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),\n\
     \x20       Ok(_) => {}\n\
     \x20       Err(error) => {\n\
     \x20           eprintln!(\"acacia runtime failed: {error}\");\n\
     \x20           std::process::exit(1);\n\
     \x20       }\n\
     \x20   }\n\
     }\n\
     \n\
     fn run() -> Result<i32, Box<dyn std::error::Error>> {\n\
     \x20   acacia_runtime::init_logging();\n\
     \x20   let values = acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())?;\n\
     \x20   let boot = acacia_runtime::AppBoot::default().launch_values(values);\n\
     \x20   Ok(acacia_runtime::run_native(boot)?)\n\
     }\n";

const HEADLESS_MAIN: &str = "fn main() {\n\
     \x20   match run() {\n\
     \x20       Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),\n\
     \x20       Ok(_) => {}\n\
     \x20       Err(error) => {\n\
     \x20           eprintln!(\"acacia runtime failed: {error}\");\n\
     \x20           std::process::exit(1);\n\
     \x20       }\n\
     \x20   }\n\
     }\n\
     \n\
     fn run() -> Result<i32, Box<dyn std::error::Error>> {\n\
     \x20   acacia_runtime::init_logging();\n\
     \x20   let values = acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())?;\n\
     \x20   let boot = acacia_runtime::AppBoot::default().launch_values(values);\n\
     \x20   Ok(acacia_runtime::run_headless_once(boot)?)\n\
     }\n";

const SERVER_MAIN: &str = "fn main() {\n\
     \x20   match run() {\n\
     \x20       Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),\n\
     \x20       Ok(_) => {}\n\
     \x20       Err(error) => {\n\
     \x20           eprintln!(\"acacia dedicated server failed: {error}\");\n\
     \x20           std::process::exit(1);\n\
     \x20       }\n\
     \x20   }\n\
     }\n\
     \n\
     fn run() -> Result<i32, Box<dyn std::error::Error>> {\n\
     \x20   acacia_runtime::init_logging();\n\
     \x20   let values = acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())?;\n\
     \x20   let boot = acacia_runtime::AppBoot::default().launch_values(values);\n\
     \x20   Ok(acacia_runtime::run_server(boot)?)\n\
     }\n";

// Keep the host binary's exports in its dynamic symbol table (macOS export trie /
// ELF dynsym) so the managed `@main` resolver can resolve a `[DllImport]` against it.
// Linux exports every symbol, not only `acacia_*`: linked plugins name their own
// exports. Windows only needs exports when managed services are selected; Rust
// plugins load through linker-section records. Every Windows host still disables
// `--gc-sections`, which would empty those plugin and script registration sections.
// Keyed on the build *target* OS and scoped to the `acacia-runtime` bin.
fn render_host_build_rs(features: &[String], project_kind: acacia_project::manifest::ProjectKind) -> String {
    let windows_exports = if features.iter().any(|feature| feature == "scripting") {
        "            println!(\"cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-all-symbols\");\n"
    } else {
        ""
    };
    let linux_tool_rpath = if project_kind == acacia_project::manifest::ProjectKind::Tool {
        concat!(
            "            if let Some(paths) = std::env::var_os(\"LD_LIBRARY_PATH\") {\n",
            "                for dir in std::env::split_paths(&paths) {\n",
            "                    let has_licenses = dir\n",
            "                        .parent()\n",
            "                        .is_some_and(|prefix| prefix.join(\"share/licenses\").is_dir());\n",
            "                    if dir.is_absolute() && has_licenses {\n",
            "                        println!(\"cargo:rustc-link-search=native={}\", dir.display());\n",
            "                    }\n",
            "                }\n",
            "            }\n",
            "            println!(\"cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-rpath,$ORIGIN/../lib\");\n",
        )
    } else {
        ""
    };
    format!(
        r#"// GENERATED by acacia-build (embedded release host).
fn main() {{
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=LD_LIBRARY_PATH");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {{
        Ok("macos") => {{
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-export_dynamic");
        }}
        Ok("linux") => {{
            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic");
{linux_tool_rpath}        }}
        Ok("windows") => {{
{windows_exports}            println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--no-gc-sections");
        }}
        _ => {{}}
    }}
}}
"#
    )
}

// Mirror the workspace `.cargo/config.toml` so the generated crate builds under
// the same settings as the ordinary runtime build. The Linux target flag is
// inert on other hosts and matches the workspace default.
pub(super) const HOST_CARGO_CONFIG: &str = "\
# GENERATED by acacia-build (embedded release host).\n\
[target.x86_64-unknown-linux-gnu]\n\
rustflags = [\"-C\", \"link-arg=-fuse-ld=mold\"]\n";

/// Escape a value for a TOML basic (double-quoted) string. Paths on the host
/// targets this route serves contain neither backslashes nor quotes, but escape
/// defensively so an unusual project directory can never corrupt the manifest.
pub(super) fn toml_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Seeds the host crate's lockfile with the engine source's, written as a
/// fresh file Cargo may update even when the engine source is read-only, as
/// in an installed engine.
pub(super) fn copy_workspace_cargo_lock(engine_root: &Path, host_dir: &Path) -> Result<(), BuildError> {
    let workspace_lock = engine_root.join("Cargo.lock");
    if workspace_lock.is_file() {
        std::fs::write(host_dir.join("Cargo.lock"), std::fs::read(workspace_lock)?)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/build/embedded_host/mod.rs"]
mod tests;

fn host_command(
    ctx: &BuildContext,
    engine_root: &Path,
    host_dir: &Path,
    host_target_dir: &Path,
    uses_host_default_layout: bool,
    shader_library: Option<&Path>,
) -> Result<std::process::Command, BuildError> {
    let target_triple = ctx.rust_target();
    let mut command = std::process::Command::new("cargo");
    acacia_engine_identity::capture::configure(&mut command, &ctx.engine_identity)?;
    command
        .arg(runtime_cargo_subcommand(ctx.target)?)
        .arg("--locked")
        .arg("--manifest-path")
        .arg(host_dir.join("Cargo.toml"))
        .args(runtime_cargo_target_args(ctx.target)?);
    if uses_host_default_layout {
        command.env_remove("CARGO_BUILD_TARGET");
    } else {
        command.arg("--target").arg(target_triple);
    }
    command
        .arg("--profile")
        .arg(ctx.runtime_cargo_profile())
        .arg("--target-dir")
        .arg(host_target_dir);
    apply_cargo_build_settings(&mut command);
    acacia_project::native_plugins::apply_runtime_role(&mut command, ctx.role);
    if let Some(shader_library) = shader_library {
        command.env("ACACIA_SHADER_LIBRARY_PATH", shader_library);
    }
    // Keep native host toolchain wiring shared with the ordinary runtime build.
    configure_runtime_build_env(ctx.target, target_triple, &mut command)?;
    super::audio_toolchain::configure(ctx, &mut command)?;
    // A project with a native plugin ships this embedded host as its game
    // executable, so it must honor the same build-std knobs as the ordinary
    // runtime. Recompiling std requires an explicit target, which selects the
    // triple-qualified artifact layout above.
    apply_runtime_build_config(ctx, &mut command);
    if ctx.profile == BuildProfile::Release {
        super::release_paths::apply(ctx, &mut command);
    }

    acacia_engine_identity::toolchain::configure(&mut command, engine_root)?;
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/build/embedded_host/toolchain.rs"]
mod toolchain_tests;
