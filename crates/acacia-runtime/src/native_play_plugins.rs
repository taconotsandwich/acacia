//! Native-plugin loading for editor play sessions.
//!
//! The standalone runtime boot (`project_boot`) loads a project's native C-ABI
//! plugins from the *built* data dir (`load_native_plugins`, keyed by the
//! generated `runtime.toml` `[native_plugins]` map) and then wires any Rust
//! scripts they carry through the S8 host (`wire_native_rust_scripts` +
//! `run_native_boot_attach`). The editor's play mode boots from the *source*
//! project instead, so it resolves each plugin's dev dylib straight out of the
//! plugin crate's `target/` dir - the same resolution `App::discover_native_plugins`
//! uses - and then reuses the *same* registration + wiring machinery. This
//! module is that shared editor entry: [`setup_native_play_plugins`] loads the
//! resolved plugins, wires + attaches their Rust scripts, and honors the S8
//! reload-safety invariant across the editor's per-session `App` teardown.
//!
//! # Relationship to standalone boot
//!
//! Divergent only in *resolution* (source dev dylib vs. built data-dir path);
//! the *registration* is identical. The load loop is a fatal-on-error mirror of
//! `boot_project`'s plugin pass, and the wiring is the exact S8 functions
//! standalone boot calls - not a fork.
//!
//! # Reload safety across play sessions (the S8 invariant, editor edition)
//!
//! The editor drops a play session's whole `App` on Stop while the editor
//! process keeps running. A script-bearing plugin's library must NEVER be
//! `dlclose`d: the host registry and every attached script blob column hold raw
//! thunk pointers *into* it, so unloading dangles them (the non-negotiable S8
//! invariant). But the session `App` owns its `DylibRegistry`, which `dlclose`s
//! every library it still holds when it drops. So, immediately after the scripts
//! are wired, this module *leaks* each script-bearing library out of the session
//! registry ([`FunctionRegistry::leak_library`]): the OS handle is forgotten,
//! the mapped code stays resident for the editor's lifetime, and the session
//! teardown can never close it. Plain (script-less) plugins are left in the
//! registry and `dlclose` normally on Stop.
//!
//! The install-once guard and the per-type ECS columns are minted into the
//! *session* world (a fresh `App` each play session), so a second play session
//! re-wires cleanly into its own fresh world - the guard is per-world, never
//! process-global. Only the leaked libraries persist across sessions.
//!
//! # Rebuilt plugins (v1 staleness rule)
//!
//! Because a script-bearing library is never unloaded, re-`dlopen`ing the same
//! path in a later session returns the still-resident *old* image: a plugin
//! rebuilt between play sessions is not picked up until the editor restarts.
//! This is the documented v1 stance ("load-once-per-editor-process"). A future
//! fresh-copy-per-session load (shadow-copy each build to a unique temp path and
//! leak the old images, exactly as `FunctionRegistry::reload` already shadow-
//! copies) would pick rebuilds up without an editor restart; it is deferred
//! because it needs a leak-aware temp-file lifecycle beyond this commit's scope.
//! Plain plugins `dlclose` on Stop and so may pick a rebuild up next session,
//! subject to the platform loader's image caching.

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

#[cfg(not(target_arch = "wasm32"))]
use acacia_app::app::DylibRegistry;
#[cfg(not(target_arch = "wasm32"))]
use acacia_app::App;

/// Load a project's native C-ABI plugins for an editor play session and wire any
/// Rust scripts they carry, mirroring the standalone boot's plugin passes.
///
/// `plugins` is `(manifest_name, plugin_crate_dir)` pairs taken from the source
/// project manifest's `[native_plugins]`. For each, the dev dylib is resolved
/// with [`acacia_dylib::dylib_output_path`] (`<crate_dir>/target/debug/lib<name>.dylib`,
/// the same layout `App::discover_native_plugins` expects from a plain
/// `cargo build`) and loaded into `app`. A missing artifact or a failed load is
/// a fatal, actionable error - the caller surfaces it exactly as any other
/// play-mode boot failure, and the editor process survives because the failed
/// session's `App` is finished and dropped normally.
///
/// After the whole set loads, Rust scripts are wired and attached through the
/// same S8 machinery standalone boot uses. Wiring is a no-op when no plugin
/// carries scripts or the `scripting-rs` feature is off. Attach must run against
/// an already-loaded world (its `PendingScriptFields` are what native attach
/// drains) and before the managed C# attach, so call this after the play world
/// is loaded and before `setup_managed_play`.
///
/// Script-bearing libraries are leaked out of `app`'s registry once wired (see
/// the module docs): they are never `dlclose`d, honoring the S8 reload-safety
/// invariant across the editor's per-session teardown.
///
/// After the scripts are wired, the editor-facing *native behaviour manifest* is
/// written into `scripts_dir` (the project's editor script-output dir, beside the
/// C# manifests) so the next project load lists these Rust scripts in the
/// Inspector attach list with their `#[field]`s. This is the "refresh on play"
/// cadence - the native analogue of the C# "Build Scripts" step. Emitting it here
/// guarantees the manifest reflects exactly the plugin image that just loaded.
#[cfg(not(target_arch = "wasm32"))]
pub fn setup_native_play_plugins(
    app: &mut App,
    plugins: &[(String, PathBuf)],
    scripts_dir: &Path,
) -> Result<(), String> {
    if plugins.is_empty() {
        return Ok(());
    }

    // Resolve + load each declared plugin's dev dylib. Fatal + actionable on a
    // missing or unloadable artifact, matching the standalone boot's plugin pass.
    let mut loaded_names = Vec::with_capacity(plugins.len());
    for (name, crate_dir) in plugins {
        let dylib = acacia_dylib::dylib_output_path(crate_dir, name, "debug");
        if !dylib.exists() {
            return Err(format!(
                "native plugin '{name}' has no compiled dylib at {}; \
                 build it (run `cargo build` in {}) before entering play",
                dylib.display(),
                crate_dir.display()
            ));
        }
        match app.load_dylib_plugin(&dylib) {
            Ok(loaded) => loaded_names.push(loaded),
            Err(err) => {
                return Err(format!(
                    "failed to load native plugin '{name}' from {}: {err}",
                    dylib.display()
                ));
            }
        }
    }

    // Wire Rust scripts through the exact S8 machinery standalone boot uses. A
    // no-op when nothing carries scripts or `scripting-rs` is off. The editor play
    // path resolves every plugin as a dev dylib (loaded into the `DylibRegistry`
    // above), so there is never a force-linked static plugin here: pass none.
    crate::rust_scripts::wire_native_rust_scripts(app, &[])
        .map_err(|err| format!("failed to wire native Rust scripts: {err}"))?;

    // Leak every script-bearing library out of the session registry NOW, before
    // attach: once wired, the host registry and (after attach) each script blob
    // column hold raw thunk pointers into these libraries, so the session App's
    // DylibRegistry must never `dlclose` them when it drops on Stop. Plain
    // plugins stay in the registry and unload normally.
    leak_script_bearing_plugins(app, &loaded_names);

    // Attach authored native Rust scripts on the (already-loaded) world, before
    // the managed attach - native attach is single-owner over PendingScriptFields.
    crate::rust_scripts::run_native_boot_attach(app)?;

    // Emit the editor-facing native behaviour manifest from the just-wired
    // registry (see `crate::native_manifest`). Written beside the C# manifests so
    // the next project load shows these Rust scripts in the Inspector attach list
    // with their `#[field]`s. A no-op when nothing was wired or the host is off.
    emit_native_behavior_manifest(app, scripts_dir)?;
    Ok(())
}

/// Write the native behaviour manifest for the scripts wired into `app` into
/// `scripts_dir` (see [`crate::native_manifest`]). A no-op when no native script
/// registry was wired for this session.
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
fn emit_native_behavior_manifest(app: &App, scripts_dir: &Path) -> Result<(), String> {
    let Some(registry) = crate::rust_scripts::native_script_registry(app) else {
        return Ok(());
    };
    crate::native_manifest::write_native_behavior_manifest(&registry, scripts_dir)
        .map_err(|err| format!("failed to write native behaviour manifest: {err}"))
}

/// Manifest emission is inert without the native scripting host: with
/// `scripting-rs` off there is no registry to read and no manifest module.
#[cfg(all(not(target_arch = "wasm32"), not(feature = "scripting-rs")))]
fn emit_native_behavior_manifest(_app: &App, _scripts_dir: &Path) -> Result<(), String> {
    Ok(())
}

/// Leak each loaded library that carries Rust scripts out of `app`'s registry so
/// it is never `dlclose`d for the editor's lifetime (see the module docs).
#[cfg(not(target_arch = "wasm32"))]
fn leak_script_bearing_plugins(app: &mut App, loaded_names: &[String]) {
    // Probe under an immutable borrow first, then mutate the registry: the two
    // borrows never overlap.
    let script_bearing: Vec<&String> = loaded_names
        .iter()
        .filter(|name| crate::rust_scripts::plugin_bears_scripts(app, name))
        .collect();
    if script_bearing.is_empty() {
        return;
    }
    let script_bearing: Vec<String> = script_bearing.into_iter().cloned().collect();
    if let Some(registry) = app.world.get_resource_mut::<DylibRegistry>() {
        for name in &script_bearing {
            registry.leak_library(name);
            tracing::info!(
                "native plugin '{name}' carries Rust scripts; kept resident for the editor \
                 process (never unloaded) to honor the script reload-safety invariant"
            );
        }
    }
}

// Serializes every unit test that mutates the `script-plugin` fixture's
// process-global counters. cargo runs unit tests in parallel and the fixture's
// statics are shared across every load of the dylib in the test process, so the
// counter-reading tests here and the S8 boot test in `rust_scripts::tests` take
// this lock to keep their exact-count assertions deterministic.
#[cfg(all(test, feature = "scripting-rs"))]
pub(crate) static SCRIPT_PLUGIN_COUNTER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(all(test, feature = "scripting-rs"))]
mod tests;
