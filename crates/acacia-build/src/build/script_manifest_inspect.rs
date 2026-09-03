//! Learning what a native plugin's scripts declare, without loading the plugin.
//!
//! A script-bearing plugin publishes its `#[script]` and `#[data]` types as the
//! canonical document [`acacia_script_manifest::ScriptManifestJson`] defines. The
//! build needs that document at two points - the embedded host graph and the
//! dev/editor snapshot - and it used to get it by dlopening the compiled
//! artifact and registering the manifest the plugin exports across the plugin
//! ABI.
//!
//! It is produced here instead, by the one program that is allowed to hold a
//! project's script code: an image the project's scripts are *linked into*. The
//! build generates a one-bin crate that depends on the plugin crate by path and
//! on the play child's manifest half, so the child's own
//! `--emit-script-manifests` renders the registry those scripts registered
//! into. Nothing is dlopened, nothing of the plugin runs beyond the record
//! builders the derive emitted, and the text that comes back is byte-identical
//! to the ABI rendering of the same manifest - which is what
//! `manifest_differential_tests` proves.
//!
//! The generated crate lives where `acacia_dylib::script_manifest_output_path`
//! puts the document it publishes - under the plugin's own target directory, one
//! directory per target triple and profile - and builds into that same target
//! directory, so the engine closure the plugin build already compiled is reused
//! rather than compiled a second time. The editor derives the document's
//! location from that same helper, which is how it reads a plugin's scripts
//! without loading the plugin.

use std::path::{Path, PathBuf};

use acacia_project::native_plugins::ResolvedNativePlugin;
use acacia_script_manifest::ScriptManifestJson;
use acacia_scripting_core::ScriptReferenceFieldRegistry;

use crate::platform::TargetPlatform;

use super::{
    cargo_jobs::append_explicit_jobs,
    embedded_host::{plugin_declares_server_feature, toml_escape},
    native_plugins::{dylib_dependency_key, explain_engine_checkout},
    runtime_toolchain::configure_runtime_build_env,
    workspace_root, CliError,
};

/// The generated crate's package and bin name.
const INSPECT_CRATE: &str = "acacia-script-manifest-inspect";

/// The child's emission flag. Spelled here rather than depended on, because the
/// build generates the image that reads it instead of linking the child itself;
/// the generated crate parses this argument through the child's own
/// `acacia_play_child::Command`, so a rename that missed this constant fails the
/// manifest differential rather than a project build.
const EMIT_SCRIPT_MANIFESTS: &str = "--emit-script-manifests";

/// One plugin's script manifest, as the inspection image published it.
pub(super) struct InspectedScriptManifest {
    /// The document the image wrote.
    pub(super) document: PathBuf,
    /// The authored node-reference metadata the document declares.
    pub(super) reference_fields: ScriptReferenceFieldRegistry,
}

/// Emit and read `plugin`'s script manifest.
///
/// `target`/`target_triple` name the machine the image has to *run* on, so they
/// are the caller's inspection host rather than the product's target, and
/// `profile` is the artifact layout directory the build already uses for this
/// plugin. The image is compiled into the plugin's own target directory, so the
/// caller must already hold that plugin's build lock
/// (`acquire_native_plugin_build_lock`) - taking it again here would deadlock
/// against the caller's own handle.
pub(super) fn inspect_plugin_script_manifest(
    plugin: &ResolvedNativePlugin,
    target: TargetPlatform,
    target_triple: &str,
    profile: &str,
    release: bool,
    server: bool,
) -> Result<InspectedScriptManifest, CliError> {
    let key = plugin.key.as_str();
    if !declares_linkable_lib(&plugin.cargo_manifest) {
        return Err(CliError::Other(format!(
            "native plugin '{key}': {} [lib].crate-type must include 'rlib' so the image that \
             publishes its script manifest can link the plugin's scripts",
            plugin.crate_dir.join("Cargo.toml").display()
        )));
    }

    let document =
        acacia_dylib::script_manifest_output_path(&plugin.crate_dir, target_triple, profile);
    let crate_dir = inspection_crate_dir(&plugin.crate_dir, target_triple, profile);
    generate_inspection_crate(plugin, &crate_dir, server)?;

    let target_dir = plugin.crate_dir.join("target");
    build_inspection_image(
        plugin,
        &crate_dir,
        &target_dir,
        target,
        target_triple,
        release,
        server,
    )?;
    let binary = target_dir
        .join(target_triple)
        .join(profile)
        .join(inspection_binary_name(target));
    emit_document(key, &binary, &document)?;

    let reference_fields = read_reference_fields(key, &document)?;
    Ok(InspectedScriptManifest {
        document,
        reference_fields,
    })
}

/// Where the generated crate for one plugin, triple and profile lives: the
/// directory `acacia_dylib::script_manifest_output_path` puts that plugin's
/// document in, so the crate sits beside the file it publishes and the build and
/// the editor share one path rule rather than agreeing by hand.
pub(super) fn inspection_crate_dir(
    plugin_crate_dir: &Path,
    target_triple: &str,
    profile: &str,
) -> PathBuf {
    let mut crate_dir =
        acacia_dylib::script_manifest_output_path(plugin_crate_dir, target_triple, profile);
    crate_dir.pop();
    crate_dir
}

/// The generated image's filename on `target`.
pub(super) fn inspection_binary_name(target: TargetPlatform) -> String {
    match target {
        TargetPlatform::Windows => format!("{INSPECT_CRATE}.exe"),
        _ => INSPECT_CRATE.to_string(),
    }
}

/// Whether a plugin manifest declares a library another Rust crate can link.
///
/// An absent `[lib].crate-type` is cargo's default `lib`, which is linkable; a
/// declared list has to name one of the linkable kinds, because a plain
/// `cdylib` is a final artifact and cannot be a dependency.
pub(super) fn declares_linkable_lib(cargo_manifest: &toml::Value) -> bool {
    let Some(crate_types) = cargo_manifest
        .get("lib")
        .and_then(|library| library.get("crate-type"))
    else {
        return true;
    };
    crate_types.as_array().is_some_and(|crate_types| {
        crate_types.iter().any(|crate_type| {
            matches!(
                crate_type.as_str(),
                Some("lib" | "rlib" | "dylib" | "proc-macro")
            )
        })
    })
}

/// Write the generated crate: its manifest, its `main.rs`, and the plugin's own
/// lock file when it has one, so the nested resolve lands on the versions the
/// plugin already builds against.
fn generate_inspection_crate(
    plugin: &ResolvedNativePlugin,
    crate_dir: &Path,
    server: bool,
) -> Result<(), CliError> {
    let src_dir = crate_dir.join("src");
    std::fs::create_dir_all(&src_dir)?;
    std::fs::write(
        crate_dir.join("Cargo.toml"),
        render_cargo_toml(plugin, server),
    )?;
    std::fs::write(src_dir.join("main.rs"), render_main_rs(plugin))?;
    let plugin_lock = plugin.crate_dir.join("Cargo.lock");
    if plugin_lock.is_file() {
        std::fs::copy(plugin_lock, crate_dir.join("Cargo.lock"))?;
    }
    Ok(())
}

/// The generated crate's manifest.
///
/// The plugin's server feature is selected exactly as
/// `configure_native_plugin_server_build` selects it on the plugin's own build
/// command, because from inside this graph the plugin is a dependency and a
/// `--features` argument would name this crate's features instead.
///
/// The engine crates are named by path so the whole graph resolves to one
/// `acacia-script-rs`: the plugin's records and the child's renderer must be the
/// same instance for the linked-in slices to be one slice. `acacia-dylib`
/// appears only when the plugin depends on it, and both engine dependencies
/// carry `std`, which is what the no-std host case used to select through the
/// plugin's own `--features` list.
pub(super) fn render_cargo_toml(plugin: &ResolvedNativePlugin, server: bool) -> String {
    let crates = workspace_root().join("crates");
    let plugin_dependency = if server && plugin_declares_server_feature(&plugin.cargo_manifest) {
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
    let dylib_dependency = match dylib_dependency_key(&plugin.cargo_manifest) {
        Some(_) => format!(
            "acacia-dylib = {{ path = \"{}\", features = [\"std\"] }}\n",
            toml_escape(&crates.join("acacia-dylib").display().to_string())
        ),
        None => String::new(),
    };
    format!(
        "# GENERATED by acacia-build (native plugin script manifest inspection).\n\
         # Rewritten on every build; edits are lost.\n\
         [package]\n\
         name = \"{INSPECT_CRATE}\"\n\
         version = \"0.0.0\"\n\
         edition = \"2021\"\n\
         publish = false\n\
         \n\
         # Isolated one-crate workspace: this crate is generated inside the\n\
         # plugin's target directory and belongs to no workspace above it.\n\
         [workspace]\n\
         \n\
         [[bin]]\n\
         name = \"{INSPECT_CRATE}\"\n\
         path = \"src/main.rs\"\n\
         \n\
         [dependencies]\n\
         {plugin_package} = {plugin_dependency}\n\
         acacia-play-child = {{ path = \"{play_child}\", default-features = false }}\n\
         acacia-script-rs = {{ path = \"{script_rs}\", default-features = false, features = [\"std\", \"plugin\"] }}\n\
         {dylib_dependency}",
        plugin_package = plugin.package_name,
        play_child = toml_escape(&crates.join("acacia-play-child").display().to_string()),
        script_rs = toml_escape(&crates.join("acacia-script-rs").display().to_string()),
    )
}

/// The generated crate's `main.rs`: the play child's command line over the
/// plugin's linked-in scripts.
pub(super) fn render_main_rs(plugin: &ResolvedNativePlugin) -> String {
    format!(
        "// GENERATED by acacia-build (native plugin script manifest inspection).\n\
         // Rewritten on every build; edits are lost.\n\
         \n\
         // The plugin's `#[script]` and `#[data]` registrations live in its\n\
         // library. `extern crate` makes that library a linker input, so the\n\
         // record slices this image renders are the plugin's own.\n\
         extern crate {crate_ident};\n\
         \n\
         use acacia_play_child::{{emit_script_manifests, Command}};\n\
         \n\
         fn main() -> std::process::ExitCode {{\n\
         \x20   match Command::parse(std::env::args_os().skip(1)) {{\n\
         \x20       Ok(Command::EmitScriptManifests(path)) => match emit_script_manifests(&path) {{\n\
         \x20           Ok(()) => std::process::ExitCode::SUCCESS,\n\
         \x20           Err(error) => fail(error.to_string()),\n\
         \x20       }},\n\
         \x20       Ok(Command::Serve) => {{\n\
         \x20           fail(\"this image publishes script manifests and serves nothing\".to_string())\n\
         \x20       }}\n\
         \x20       Err(error) => fail(error.to_string()),\n\
         \x20   }}\n\
         }}\n\
         \n\
         fn fail(message: String) -> std::process::ExitCode {{\n\
         \x20   eprintln!(\"{INSPECT_CRATE}: {{message}}\");\n\
         \x20   std::process::ExitCode::FAILURE\n\
         }}\n",
        crate_ident = plugin.library_name.replace('-', "_"),
    )
}

/// Compile the generated image into the plugin's own target directory.
fn build_inspection_image(
    plugin: &ResolvedNativePlugin,
    crate_dir: &Path,
    target_dir: &Path,
    target: TargetPlatform,
    target_triple: &str,
    release: bool,
    server: bool,
) -> Result<(), CliError> {
    let key = plugin.key.as_str();
    let mut command = std::process::Command::new("cargo");
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(crate_dir.join("Cargo.toml"))
        .arg("--bin")
        .arg(INSPECT_CRATE)
        .arg("--target")
        .arg(target_triple)
        .arg("--target-dir")
        .arg(target_dir);
    if release {
        command.arg("--release");
    }
    append_explicit_jobs(&mut command);
    // The plugin's build script reads this to select its dedicated-server shape,
    // exactly as `configure_native_plugin_server_build` sets it on the plugin's
    // own build command; the feature selection itself is in the manifest above,
    // because from inside this graph the plugin is a dependency.
    command.env_remove("ACACIA_SERVER");
    if server {
        command.env("ACACIA_SERVER", "1");
    }
    configure_runtime_build_env(target, target_triple, &mut command)?;
    let status = command.status().map_err(|error| {
        CliError::Other(format!(
            "native plugin '{key}': failed to run the script manifest inspection build: {error}"
        ))
    })?;
    if !status.success() {
        return Err(explain_engine_checkout(
            &plugin.crate_dir,
            CliError::Other(format!(
                "native plugin '{key}': the script manifest inspection image failed to build \
                 ({status})"
            )),
        ));
    }
    Ok(())
}

/// Run the image and let it write the document.
fn emit_document(key: &str, binary: &Path, document: &Path) -> Result<(), CliError> {
    let output = std::process::Command::new(binary)
        .arg(EMIT_SCRIPT_MANIFESTS)
        .arg(document)
        .output()
        .map_err(|error| {
            CliError::Other(format!(
                "native plugin '{key}': failed to run {}: {error}",
                binary.display()
            ))
        })?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "native plugin '{key}': {} exited with {}:\n{}",
            binary.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim_end()
        )));
    }
    Ok(())
}

/// Read the emitted document and project the metadata the build consumes.
fn read_reference_fields(
    key: &str,
    document: &Path,
) -> Result<ScriptReferenceFieldRegistry, CliError> {
    let text = std::fs::read_to_string(document).map_err(|error| {
        CliError::Other(format!(
            "native plugin '{key}': the script manifest at {} could not be read: {error}",
            document.display()
        ))
    })?;
    let manifest: ScriptManifestJson = serde_json::from_str(&text).map_err(|error| {
        CliError::Other(format!(
            "native plugin '{key}': the script manifest at {} is not a manifest document: {error}",
            document.display()
        ))
    })?;
    acacia_script_rs::document_script_reference_fields(&manifest).map_err(|error| {
        CliError::Other(format!(
            "native plugin '{key}' has invalid reference metadata: {error}"
        ))
    })
}
