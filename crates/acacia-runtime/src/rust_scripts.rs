//! Boot wiring for native Rust-script plugins.
//!
//! Native Rust scripts ride the existing `[native_plugins]` vehicle: a script
//! plugin is an ordinary acacia-dylib plugin (it exports `_acacia_manifest`, so
//! the loader accepts it) that *also* exports the script payload symbol
//! `_acacia_scripts_v1` ([`acacia_script_rs::SCRIPTS_MANIFEST_SYMBOL`]). This
//! module is the host side that, once the vehicle has loaded every plugin,
//! probes each one for that optional payload and, for the plugins that carry it,
//! registers their script types, mints an ECS blob column per type, and installs
//! the four lifecycle systems plus the despawn-teardown observer.
//!
//! # Where boot calls in
//!
//! - [`wire_native_rust_scripts`] runs once in `project_boot`, right after the
//!   native plugins (dev dylibs and release static plugins) are loaded, so every
//!   script-bearing plugin is already present when it probes.
//! - [`run_native_boot_attach`] runs on the freshly-loaded startup world, before
//!   the managed (C#) boot attach, because the native attach router is
//!   single-owner over `PendingScriptFields` (it removes each native name as it
//!   attaches, so the managed pass never sees a name a native script claimed).
//! - [`plugin_bears_scripts`] lets the plugin loader skip hot-reload watching for
//!   a script-bearing plugin (see the hot-reload note below).
//!
//! # Hot reload (the v1 safety stance)
//!
//! The host-side registry holds raw thunk pointers *into* the plugin library, and
//! every attached instance is a blob column whose drop/callback thunks live in
//! that library. If the vehicle hot-reloaded (dlclose'd) a script-bearing plugin,
//! every one of those pointers would dangle. A fully safe reload (tear every
//! instance down and purge the registry *before* the old library drops, then
//! re-register and re-attach) is a subsystem of its own and is deferred. v1 is
//! trivially safe instead: [`plugin_bears_scripts`] tells the loader **not to
//! watch** a script-bearing plugin, so such a plugin is never reloaded, never
//! dropped, and its thunk pointers never dangle. Its scripts are wired once at
//! boot and stay put for the life of the process.
//!
//! # Feature gating
//!
//! The whole subsystem is behind the optional `scripting-rs` feature (the
//! `acacia-script-rs` engine package). With it off, `acacia-script-rs` is not in
//! the dependency graph at all and every entry point below is a no-op stub, so
//! the runtime - and any C#-less build - compiles and boots unchanged. This is
//! the same cfg-gated real-impl-or-stub shape the managed scripting host uses.

#[cfg(feature = "scripting-rs")]
mod wiring {
    use std::sync::Arc;

    use acacia_app::app::DylibRegistry;
    use acacia_app::App;
    use acacia_ecs::Resource;
    use acacia_script_rs::{
        attach_pending_native_scripts, install_declared_script_nodes,
        install_native_script_teardown_observer, native_script_attach_key,
        native_script_fixed_update_key, native_script_late_update_key, native_script_update_key,
        register_script_components, resolve_script_access, run_native_fixed_update,
        run_native_late_update, run_native_update, ForeignClaim, ForeignClaimTable,
        NativeScriptRegistry, ResourceAccessRegistry, ScriptManifest, ScriptsManifestFn,
        NATIVE_SCRIPT_ATTACH_PHASE, NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
        NATIVE_SCRIPT_LATE_UPDATE_PHASE, NATIVE_SCRIPT_UPDATE_PHASE, SCRIPTS_MANIFEST_SYMBOL,
    };
    use acacia_scripting_core::time::TimeResource;
    use acacia_scripting_core::ScriptTypeMap;

    // Schedule set labels for the four native lifecycle systems. Distinct from the
    // managed lifecycle-graph sets, so native and managed nodes never share a set.
    const ATTACH_SET: &str = "acacia_native_scripts_attach";
    const UPDATE_SET: &str = "acacia_native_scripts_update";
    const FIXED_UPDATE_SET: &str = "acacia_native_scripts_fixed_update";
    const LATE_UPDATE_SET: &str = "acacia_native_scripts_late_update";

    /// Install-once guard and shared owner of the host-side registry.
    ///
    /// Its presence in the world means the native systems are already installed,
    /// so [`wire_native_rust_scripts`] is idempotent. It also *owns* the
    /// `Arc<NativeScriptRegistry>` for the process, keeping it alive for the four
    /// runner closures and the teardown observer that each hold a clone.
    struct NativeScriptRegistryHandle(Arc<NativeScriptRegistry>);
    impl Resource for NativeScriptRegistryHandle {}

    /// Whether the loaded native plugin `lib_name` carries a Rust-script payload
    /// (exports `_acacia_scripts_v1`). Used by the plugin loader to skip hot-reload
    /// watching for script-bearing plugins (see the module docs on reload safety).
    pub(crate) fn plugin_bears_scripts(app: &App, lib_name: &str) -> bool {
        let Some(registry) = app.world.get_resource::<DylibRegistry>() else {
            return false;
        };
        // SAFETY: when present, `_acacia_scripts_v1` is exactly a `ScriptsManifestFn`
        // by the script-plugin ABI. A plain plugin lacks the symbol, which
        // `symbol_value` reports as `Ok(None)` rather than an error - so this is a
        // pure presence probe, never a call.
        matches!(
            unsafe {
                registry.symbol_value::<ScriptsManifestFn>(lib_name, SCRIPTS_MANIFEST_SYMBOL)
            },
            Ok(Some(_))
        )
    }

    /// Wire every native plugin's Rust scripts into `app` (install-once).
    ///
    /// Probes two manifest sources for the `_acacia_scripts_v1` payload and, for
    /// the plugins that carry it, registers their manifests into one host-side
    /// registry (all-or-nothing - any ABI mismatch, malformed manifest, Rust-vs-Rust
    /// duplicate, or cross-language collision returns a hard error naming the
    /// offender), mints an ECS blob column per script type, and installs the four
    /// lifecycle systems plus the teardown observer. A no-op when no plugin carries
    /// scripts, or when already wired.
    ///
    /// The two sources are:
    /// 1. Every dynamically loaded plugin in the [`DylibRegistry`] (dev dylibs and
    ///    release dynamic plugins), probed via `symbol_value`.
    /// 2. A release/dist force-linked static plugin, named in `static_plugin_names`
    ///    (empty for dev/editor builds). Its objects are linked straight into the
    ///    host executable - there is no dylib and no `DylibRegistry` entry - so its
    ///    payload symbol is probed out of the host image itself, the way the managed
    ///    `@main` resolver reaches a static plugin's FFI exports.
    pub(crate) fn wire_native_rust_scripts(
        app: &mut App,
        static_plugin_names: &[String],
    ) -> Result<(), String> {
        // Install-once: a second call - or a later reload arrival - is a no-op.
        if app
            .world
            .get_resource::<NativeScriptRegistryHandle>()
            .is_some()
        {
            return Ok(());
        }

        // Collect every script payload getter from both manifest sources.
        let mut getters: Vec<(String, ScriptsManifestFn)> = Vec::new();

        // Source 1 - dynamically loaded plugins (dev dylibs and release dynamic
        // plugins) held in the `DylibRegistry`. A pure-static boot never creates
        // that resource, so its absence is simply "no dynamic plugins", not a
        // reason to stop: the static source below may still carry scripts.
        if let Some(registry) = app.world.get_resource::<DylibRegistry>() {
            let names: Vec<String> = registry
                .loaded_libraries()
                .map(|meta| meta.name.clone())
                .collect();
            for name in &names {
                // SAFETY: when present, the symbol has the `ScriptsManifestFn` type per
                // the ABI; absence yields `Ok(None)` (a plain, script-less plugin).
                match unsafe {
                    registry.symbol_value::<ScriptsManifestFn>(name, SCRIPTS_MANIFEST_SYMBOL)
                } {
                    Ok(Some(getter)) => getters.push((name.clone(), getter)),
                    Ok(None) => {}
                    Err(err) => {
                        return Err(format!(
                            "failed to probe native plugin '{name}' for Rust scripts: {err}"
                        ))
                    }
                }
            }
        }

        // Source 2 - a release/dist force-linked static plugin. The CLI links at
        // most one native plugin's objects straight into the host executable (the
        // `use_static` path requires exactly one), so its `_acacia_scripts_v1` lives
        // in this process image, not in any dlopen'd library, and never appears in
        // the `DylibRegistry`. Reach it the way the managed `@main` resolver reaches
        // a static plugin's FFI exports: probe the host image itself. Skipped when
        // `static_plugin_names` is empty (dev/editor builds load dynamic dylibs).
        if let Some(name) = static_plugin_names.first() {
            // SAFETY: when present, `_acacia_scripts_v1` in the host image has exactly
            // the `ScriptsManifestFn` type per the script-plugin ABI; absence yields
            // `Ok(None)` (a static plugin that carries no Rust scripts). A pure
            // presence probe, never a call. At most one static plugin exists per
            // binary, so the single host-image scripts symbol maps to it.
            match unsafe {
                acacia_dylib::main_program_symbol_value::<ScriptsManifestFn>(
                    SCRIPTS_MANIFEST_SYMBOL,
                )
            } {
                Ok(Some(getter)) => getters.push((name.clone(), getter)),
                Ok(None) => {}
                Err(err) => {
                    return Err(format!(
                        "failed to probe host image for static native plugin '{name}' Rust scripts: {err}"
                    ))
                }
            }
        }

        if getters.is_empty() {
            return Ok(()); // no plugin carries Rust scripts
        }

        // Cross-language collision seam: every C# script id already claimed.
        let foreign = build_foreign_claims(app);

        // Register every script-bearing plugin's manifest into one registry.
        // All-or-nothing: on any error nothing is installed (the local registry is
        // dropped) and boot fails naming the offending plugin.
        let mut registry = NativeScriptRegistry::new();
        for (name, getter) in &getters {
            // SAFETY: the getter is the plugin's `_acacia_scripts_v1`. It returns a
            // pointer to a `'static` ScriptManifest baked into the plugin, valid for
            // as long as the plugin stays loaded. Script-bearing plugins are never
            // hot-reloaded in v1 (see `plugin_bears_scripts` / the plugin loader), so
            // the plugin - and the manifest it points at - lives for the process. The
            // derive-emitted getter only returns a static address and never panics.
            let manifest_ptr = unsafe { getter() };
            if manifest_ptr.is_null() {
                return Err(format!(
                    "native plugin '{name}' returned a null Rust-script manifest"
                ));
            }
            // SAFETY: a non-null pointer to a valid, `'static` ABI-v1 ScriptManifest
            // per the contract above.
            let manifest: &ScriptManifest = unsafe { &*manifest_ptr };
            // SAFETY: `manifest` is a valid ABI-v1 manifest whose record/name/access
            // pointers reference live static plugin bytes; register_manifest only reads
            // it and never invokes a thunk.
            unsafe { registry.register_manifest(manifest, Some(&foreign)) }.map_err(|err| {
                format!("native plugin '{name}' has an invalid Rust-script manifest: {err}")
            })?;
        }

        // A plugin declared the scripts ABI but registered no script types: there is
        // nothing to schedule, so install nothing and keep zero per-frame overhead.
        if registry.is_empty() {
            return Ok(());
        }

        // Mint one dynamic ECS blob column per script type (host issues the ids).
        register_script_components(&mut app.world, &mut registry)
            .map_err(|err| format!("failed to register native Rust-script components: {err}"))?;

        // Resolve each script's declared access into a real `acacia_ecs::Access`,
        // now that every script column exists (so a declaration naming a sibling
        // script type resolves). A bad declaration is a hard boot error naming the
        // script, the list, and the offending name. Exclusive scripts (no
        // declared access) are left untouched - the runner runs them alone.
        let resource_access = build_resource_access_registry();
        resolve_script_access(&app.world, &mut registry, &resource_access).map_err(|err| {
            format!("failed to resolve native Rust-script declared access: {err}")
        })?;

        // Install a per-stage, access-carrying parallel node for every *declared*
        // script type (one that resolved an `Access`), so those scripts run
        // concurrently over their declared views instead of in the world-exclusive
        // runners. Undeclared scripts keep the exclusive runners installed below,
        // which filter themselves to exclusive types, so nothing runs twice. This
        // reads the finished registry before it is shared, extracting everything
        // each node needs (thunks, ids, access), so the nodes are self-contained.
        let declared_nodes = install_declared_script_nodes(&mut app.schedule, &registry);
        if declared_nodes > 0 {
            tracing::debug!(
                "installed {declared_nodes} declared native Rust-script parallel node(s)"
            );
        }

        // Share the finished registry (Send + Sync via its fn-pointer thunks) into
        // the teardown observer and the four lifecycle runners.
        let handle = Arc::new(registry);
        install_native_script_teardown_observer(&mut app.world, handle.clone());
        install_lifecycle_systems(app, &handle);

        // Keep the registry alive for the process and mark wiring done.
        app.world
            .insert_resource(NativeScriptRegistryHandle(handle));
        Ok(())
    }

    /// Install the attach router and the three per-stage runners into the schedule,
    /// each at its contracted phase and node key, capturing a clone of the shared
    /// registry.
    fn install_lifecycle_systems(app: &mut App, handle: &Arc<NativeScriptRegistry>) {
        let attach = handle.clone();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_ATTACH_PHASE,
            native_script_attach_key(),
            ATTACH_SET,
            move |world| {
                let report = attach_pending_native_scripts(world, &attach);
                if report.failed() > 0 {
                    tracing::warn!(
                        "native Rust-script attach pass recorded {} failure(s)",
                        report.failed()
                    );
                }
            },
        );

        let update = handle.clone();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_UPDATE_PHASE,
            native_script_update_key(),
            UPDATE_SET,
            move |world| {
                run_native_update(world, &update);
            },
        );

        let fixed = handle.clone();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
            native_script_fixed_update_key(),
            FIXED_UPDATE_SET,
            move |world| {
                run_native_fixed_update(world, &fixed);
            },
        );

        let late = handle.clone();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_LATE_UPDATE_PHASE,
            native_script_late_update_key(),
            LATE_UPDATE_SET,
            move |world| {
                run_native_late_update(world, &late);
            },
        );
    }

    /// Attach authored native Rust scripts on the startup world, once, at boot.
    ///
    /// Runs before the managed boot attach so the native single-owner attach
    /// claims its names first. A no-op when nothing was wired. Any attach failure
    /// is a hard boot error naming the failed scripts.
    pub(crate) fn run_native_boot_attach(app: &mut App) -> Result<(), String> {
        let handle = match app.world.get_resource::<NativeScriptRegistryHandle>() {
            Some(handle) => handle.0.clone(),
            None => return Ok(()), // nothing wired
        };
        let report = attach_pending_native_scripts(&mut app.world, &handle);
        if report.failed() > 0 {
            let details = report
                .failures
                .iter()
                .map(|failure| {
                    format!(
                        "{} on entity {:?}: {:?}",
                        failure.script, failure.entity, failure.error
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            return Err(format!(
                "failed to attach {} authored native Rust script(s): {details}",
                report.failed()
            ));
        }
        Ok(())
    }

    /// The wired host-side native script registry for `app`, if any was wired.
    ///
    /// Returns a clone of the shared `Arc` owned by [`NativeScriptRegistryHandle`]
    /// so a caller - the editor's native-manifest emission - can read every
    /// registered script's identity and `#[field]`s without holding a world
    /// borrow. `None` when nothing was wired (no script-bearing plugin, or the
    /// plugins registered zero script types), matching the "no manifest to write"
    /// case exactly.
    pub(crate) fn native_script_registry(app: &App) -> Option<Arc<NativeScriptRegistry>> {
        app.world
            .get_resource::<NativeScriptRegistryHandle>()
            .map(|handle| handle.0.clone())
    }

    /// Build the resource-name allowlist declared script access resolves against.
    ///
    /// The engine keys resources by [`TypeId`](std::any::TypeId) alone and has no
    /// resource-name registry, so this is the one honest source of "which resource
    /// does this name mean": a curated set of the engine's script-facing resources,
    /// each registered under its canonical name with its real `TypeId`. A declared
    /// resource name that is not here is a hard load error - v1 narrows resource
    /// access to this known set, which grows as more resources are exposed. (No
    /// per-resource engine change: the runtime, which can name every engine
    /// resource, populates the set here.)
    fn build_resource_access_registry() -> ResourceAccessRegistry {
        let mut resources = ResourceAccessRegistry::new();
        // Engine frame time - the canonical script-facing resource (a script reads
        // it for delta/elapsed via `cx.resource::<TimeResource>()`).
        resources.register::<TimeResource>("TimeResource");
        resources
    }

    /// Build the cross-language collision seam from the managed script table.
    ///
    /// Every C# script id already claimed becomes a [`ForeignClaim`], so a Rust
    /// script that hashes to the same id in the shared identity space is a hard
    /// load error naming both. The `ScriptTypeMap` resource is populated only by
    /// the C# host, so with the C# scripting feature off (or before any C# script
    /// registers) it is absent and this yields an empty table - native Rust scripts
    /// then boot with no foreign claims, exactly as a C#-less build needs. The ids
    /// are inserted directly (the map's keys are already the shared-space ids),
    /// which is the exact space `register_manifest` checks a Rust id against.
    fn build_foreign_claims(app: &App) -> ForeignClaimTable {
        let mut foreign = ForeignClaimTable::new();
        if let Some(types) = app.world.get_resource::<ScriptTypeMap>() {
            for id in types.iter_script_types() {
                if let Some(name) = types.type_name(*id) {
                    foreign.insert(
                        *id,
                        ForeignClaim {
                            name: name.to_owned(),
                            language: "C#",
                        },
                    );
                }
            }
        }
        foreign
    }
}

#[cfg(feature = "scripting-rs")]
pub(crate) use wiring::{
    native_script_registry, plugin_bears_scripts, run_native_boot_attach, wire_native_rust_scripts,
};

#[cfg(all(test, feature = "scripting-rs"))]
mod tests;

// No-op stubs for a runtime built without the Rust-scripting host. Boot calls
// these unconditionally (the Wave 3B stub pattern); with the feature off there is
// no `acacia-script-rs` in the graph, so every entry is a clean no-op.
#[cfg(not(feature = "scripting-rs"))]
pub(crate) fn plugin_bears_scripts(_app: &acacia_app::App, _lib_name: &str) -> bool {
    false
}

#[cfg(not(feature = "scripting-rs"))]
pub(crate) fn wire_native_rust_scripts(
    _app: &mut acacia_app::App,
    _static_plugin_names: &[String],
) -> Result<(), String> {
    Ok(())
}

#[cfg(not(feature = "scripting-rs"))]
pub(crate) fn run_native_boot_attach(_app: &mut acacia_app::App) -> Result<(), String> {
    Ok(())
}
