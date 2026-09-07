//! Boot wiring for native Rust-script plugins.
//!
//! Native Rust scripts ride the existing `[native_plugins]` vehicle: a script
//! plugin is an ordinary acacia-dylib plugin (it exports `_acacia_manifest`, so
//! the loader accepts it) that *also* exports the script payload symbol
//! `_acacia_scripts` ([`acacia_script_rs::SCRIPTS_MANIFEST_SYMBOL`]). This
//! module is the host side that, once the vehicle has loaded every plugin,
//! probes each one for that optional payload and, for the plugins that carry it,
//! registers their script and data types, exposes both host registries, mints an
//! ECS blob column per script type, and installs the three lifecycle runners
//! plus the despawn-teardown observer when scripts are present.
//!
//! # Where boot calls in
//!
//! - [`wire_native_rust_scripts`] runs once in `project_boot`, right after the
//!   native plugins (dev dylibs and release-embedded plugins) are ready, so every
//!   script-bearing plugin is already present when it probes.
//! - [`route_pending_native_scripts`] is called first by the shared script
//!   routing pass. It removes each native name from `PendingScriptFields` before
//!   the managed router sees the remainder.
//! - [`plugin_bears_scripts`] lets the plugin loader skip hot-reload watching for
//!   a script-bearing plugin (see the hot-reload note below).
//!
//! # Hot reload safety
//!
//! The host-side registries hold raw thunk pointers *into* the plugin library,
//! and every attached script instance is a blob column whose drop/callback
//! thunks live in that library. If the vehicle hot-reloaded (dlclose'd) a
//! Rust-manifest plugin, every one of those pointers would dangle. A fully safe
//! reload (tear every instance down and purge both registries *before* the old
//! library drops, then re-register and re-attach) is a subsystem of its own and
//! is unsupported.
//! [`plugin_bears_scripts`] tells the loader **not to
//! watch** a script-bearing plugin, so such a plugin is never reloaded, never
//! dropped, and its thunk pointers never dangle. Its scripts are wired once at
//! boot and stay put for the life of the process.
//!
//! The module exists only when the `acacia-script-rs` engine package is selected.

mod wiring {
    use std::sync::Arc;

    #[cfg(feature = "native-plugin-dylib")]
    use acacia_app::app::DylibRegistry;
    use acacia_app::{App, ApplicationSignal, ApplicationSignalCursor};
    use acacia_ecs::Resource;
    #[cfg(feature = "scripting")]
    use acacia_script_rs::ForeignClaim;
    #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
    use acacia_script_rs::SCRIPTS_MANIFEST_SYMBOL;
    use acacia_script_rs::{
        attach_pending_native_scripts, install_declared_script_nodes,
        install_native_script_teardown_observer, native_script_application_signal_key,
        native_script_fixed_update_key, native_script_late_update_key, native_script_update_key,
        register_native_manifest, register_script_components, resolve_script_access,
        run_native_application_signal, run_native_fixed_update, run_native_late_update,
        run_native_update, Callback, EventAccessRegistry, ForeignClaimTable, NativeDataRegistry,
        NativeScriptRegistry, ResourceAccessRegistry, ScriptManifest, ScriptsManifestFn,
        NATIVE_SCRIPT_APPLICATION_SIGNAL_PHASE, NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
        NATIVE_SCRIPT_LATE_UPDATE_PHASE, NATIVE_SCRIPT_UPDATE_PHASE,
    };
    use acacia_scripting_core::schedule_sets::{
        NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET,
        NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET,
    };
    use acacia_scripting_core::time::{install_script_time, TimeResource};
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::ScriptTypeMap;
    use acacia_scripting_core::{NativeScriptClaims, ScriptReferenceFieldRegistry};

    /// Install-once guard and shared owner of the host-side registry.
    ///
    /// Its presence in the world means the native systems are already installed,
    /// so [`wire_native_rust_scripts`] is idempotent. It also *owns* the
    /// `Arc<NativeScriptRegistry>` for the process, keeping it alive for the four
    /// runner closures and the teardown observer that each hold a clone.
    struct NativeScriptRegistryHandle(Arc<NativeScriptRegistry>);
    impl Resource for NativeScriptRegistryHandle {}

    /// Install-once guard and shared owner of the native data-type registry.
    ///
    /// Every discovered Rust manifest installs this resource, including a
    /// plugin that declares data types but no scripts. In that case no script
    /// registry or schedule node is installed, preserving zero per-frame cost.
    struct NativeDataRegistryHandle(Arc<NativeDataRegistry>);
    impl Resource for NativeDataRegistryHandle {}

    /// Whether the loaded native plugin `lib_name` carries a Rust manifest
    /// payload (exports `_acacia_scripts`). Used by the plugin loader to skip
    /// hot-reload watching for plugins whose script or data thunks the host may
    /// retain (see the module docs on reload safety).
    #[cfg(feature = "native-plugin-dylib")]
    pub(crate) fn plugin_bears_scripts(app: &App, lib_name: &str) -> bool {
        let Some(registry) = app.world.get_resource::<DylibRegistry>() else {
            return false;
        };
        // SAFETY: when present, `_acacia_scripts` is exactly a `ScriptsManifestFn`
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

    /// Wire every native plugin's Rust script and data types into `app`
    /// (install-once).
    ///
    /// Probes two manifest sources for the `_acacia_scripts` payload and, for
    /// the plugins that carry it, registers their manifests into one host-side
    /// registries (all-or-nothing - any ABI mismatch, malformed manifest,
    /// duplicate, or identity collision returns a hard error naming the
    /// offender), exposes the data registry, and, when scripts exist, mints ECS
    /// blob columns and installs the lifecycle systems plus teardown observer. A
    /// no-op when no plugin exports the ABI, or when already wired.
    ///
    /// The two sources are:
    /// 1. Every dynamically loaded plugin in the [`DylibRegistry`] (dev/editor
    ///    dylibs), probed via `symbol_value`.
    /// 2. The release-embedded plugin named in `embedded_plugin_names`. It is a
    ///    dependency in the host cargo graph and has no `DylibRegistry` entry,
    ///    so its payload is probed from the host image.
    pub(crate) fn wire_native_rust_scripts(
        app: &mut App,
        embedded_plugin_names: &[String],
    ) -> Result<(), String> {
        // Install-once: a second call - or a later reload arrival - is a no-op.
        if app
            .world
            .get_resource::<NativeDataRegistryHandle>()
            .is_some()
        {
            return Ok(());
        }

        #[cfg(not(feature = "native-plugin-embedded"))]
        let _ = embedded_plugin_names;

        #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
        let mut getters: Vec<(String, ScriptsManifestFn)> = Vec::new();
        #[cfg(not(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded")))]
        let getters: Vec<(String, ScriptsManifestFn)> = Vec::new();

        #[cfg(feature = "native-plugin-dylib")]
        {
            if let Some(registry) = app.world.get_resource::<DylibRegistry>() {
                let names: Vec<String> = registry
                    .loaded_libraries()
                    .map(|meta| meta.name.clone())
                    .collect();
                for name in &names {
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
        }

        #[cfg(feature = "native-plugin-embedded")]
        {
            if let Some(name) = embedded_plugin_names.first() {
                match unsafe {
                    acacia_dylib::main_program_symbol_value::<ScriptsManifestFn>(
                        SCRIPTS_MANIFEST_SYMBOL,
                    )
                } {
                    Ok(Some(getter)) => getters.push((name.clone(), getter)),
                    Ok(None) => {}
                    Err(err) => {
                        return Err(format!(
                            "failed to probe host image for embedded native plugin '{name}' Rust scripts: {err}"
                        ))
                    }
                }
            }
        }

        if getters.is_empty() {
            return Ok(()); // no plugin exports the Rust manifest ABI
        }

        wire_manifest_getters(app, &getters)
    }

    /// Validate and install the already-discovered Rust manifest getters.
    /// Kept separate from symbol discovery so every source follows one
    /// transactional registration and installation path.
    pub(super) fn wire_manifest_getters(
        app: &mut App,
        getters: &[(String, ScriptsManifestFn)],
    ) -> Result<(), String> {
        // Cross-language collision seam: every C# script id already claimed.
        let foreign = build_foreign_claims(app);

        // Register every plugin manifest into paired script and data registries.
        // All-or-nothing: on any error nothing is installed (the local registries
        // are dropped) and boot fails naming the offending plugin.
        let mut registry = NativeScriptRegistry::new();
        let mut data_registry = NativeDataRegistry::new();
        for (name, getter) in getters {
            // SAFETY: the getter is the plugin's `_acacia_scripts`. It returns a
            // pointer to a `'static` ScriptManifest baked into the plugin, valid for
            // as long as the plugin stays loaded. Script-bearing plugins are never
            // hot-reloaded (see `plugin_bears_scripts` / the plugin loader), so
            // the plugin - and the manifest it points at - lives for the process. The
            // derive-emitted getter only returns a static address and never panics.
            let manifest_ptr = unsafe { getter() };
            if manifest_ptr.is_null() {
                return Err(format!(
                    "native plugin '{name}' script entry point `_acacia_scripts` faulted or \
                     returned a null manifest"
                ));
            }
            // SAFETY: a non-null pointer to a valid, `'static` ScriptManifest
            // per the contract above.
            let manifest: &ScriptManifest = unsafe { &*manifest_ptr };
            // SAFETY: `manifest` uses the current ABI revision and its
            // script/data record spans reference live embedded plugin bytes. The
            // plugin ABI requires every represented type to be Send + Sync +
            // 'static with matching layout and lifecycle glue. These libraries
            // remain loaded for the process, so retained thunks stay callable.
            unsafe {
                register_native_manifest(
                    &mut registry,
                    &mut data_registry,
                    manifest,
                    Some(&foreign),
                )
            }
            .map_err(|err| format!("native plugin '{name}' has an invalid Rust manifest: {err}"))?;
        }

        let data_handle = Arc::new(data_registry);

        // Data-only plugins still publish their registry for editor inspection,
        // but install no script scheduling, columns, clock or teardown observer.
        if registry.is_empty() {
            app.world
                .insert_resource(NativeDataRegistryHandle(data_handle));
            return Ok(());
        }

        // The reverse of the foreign-claims seam above: publish every Rust claim
        // on the shared identity space so a C# script registering *after* this
        // wiring - the editor Play order - is refused rather than booting on top
        // of a Rust script's id.
        let mut claims = NativeScriptClaims::new();
        for entry in registry.iter() {
            claims.insert(entry.type_id(), entry.name().as_str());
        }
        app.world.insert_resource(claims);

        let native_reference_fields = registry.script_reference_fields().map_err(|error| {
            format!("native Rust-script reference metadata is invalid: {error}")
        })?;
        let mut reference_fields = app
            .world
            .get_resource::<ScriptReferenceFieldRegistry>()
            .map(|reference_fields| reference_fields.clone())
            .unwrap_or_default();
        reference_fields
            .merge(&native_reference_fields)
            .map_err(|error| {
                format!("native Rust-script reference metadata is invalid: {error}")
            })?;

        // Mint one dynamic ECS blob column per script type (host issues the ids).
        register_script_components(&mut app.world, &mut registry)
            .map_err(|err| format!("failed to register native Rust-script components: {err}"))?;

        // Install the script-facing resource allowlist. Its accessors are
        // instantiated *here*, in the host binary, which is what lets a script in a
        // plugin dylib reach a resource at all: the plugin's own `TypeId` for a
        // resource is a different number from the host's, so a script resolves by
        // canonical name and calls the host's accessor. The same table gates
        // declared access below, so a declaration and the runtime reach cannot
        // disagree.
        registry.set_resource_access(build_resource_access_registry());

        // The same seam for event streams, which the world keys by `TypeId` too:
        // the reader a script polls with is instantiated here, in the host, so a
        // plugin-side event read reaches the host's real queue rather than a
        // stream keyed by the plugin's own `TypeId` (which is always empty).
        registry.set_event_access(build_event_access_registry());

        // Resolve each script's declared access into a real `acacia_ecs::Access`,
        // now that every script column exists (so a declaration naming a sibling
        // script type resolves). A bad declaration is a hard boot error naming the
        // script, the list, and the offending name. Exclusive scripts (no
        // declared access) are left untouched - the runner runs them alone.
        resolve_script_access(&app.world, &mut registry).map_err(|err| {
            format!("failed to resolve native Rust-script declared access: {err}")
        })?;
        app.world.insert_resource(reference_fields);

        // Install the script clock before any script node: a script reads frame
        // time as `cx.delta_time()` / `cx.resource::<TimeResource>()`, and this is
        // the resource behind both. The managed C# host installs the same driver
        // (keyed, so a build with both hosts still ticks it once); a Rust-only game
        // has no managed host, so without this call the clock would never advance.
        install_script_time(app);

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
        // the teardown observer and the three lifecycle runners.
        let handle = Arc::new(registry);
        install_native_script_teardown_observer(&mut app.world, handle.clone());
        install_lifecycle_systems(app, &handle);

        // Keep the registry alive for the process and mark wiring done.
        app.world
            .insert_resource(NativeScriptRegistryHandle(handle));
        app.world
            .insert_resource(NativeDataRegistryHandle(data_handle));
        Ok(())
    }

    /// Install the three per-stage runners plus the application-signal runner
    /// into the schedule, each at its contracted phase and node key, capturing a
    /// clone of the shared registry. The shared end-of-frame script routing pass
    /// owns attachment.
    fn install_lifecycle_systems(app: &mut App, handle: &Arc<NativeScriptRegistry>) {
        let update = handle.clone();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_UPDATE_PHASE,
            native_script_update_key(),
            NATIVE_SCRIPTS_UPDATE_SET,
            move |world| {
                run_native_update(world, &update);
            },
        );

        let fixed = handle.clone();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
            native_script_fixed_update_key(),
            NATIVE_SCRIPTS_FIXED_UPDATE_SET,
            move |world| {
                run_native_fixed_update(world, &fixed);
            },
        );

        let late = handle.clone();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_LATE_UPDATE_PHASE,
            native_script_late_update_key(),
            NATIVE_SCRIPTS_LATE_UPDATE_SET,
            move |world| {
                run_native_late_update(world, &late);
            },
        );

        let signals = handle.clone();
        // The cursor lives in the system itself, not in a resource: it is
        // per-host bookkeeping ("which edges has *this* dispatcher consumed"),
        // and the managed host owns a second, independent one. Owning it here is
        // what makes `on_application_quit` fire exactly once however many times
        // exit is requested.
        let mut cursor = ApplicationSignalCursor::new();
        app.schedule.upsert_exclusive_system(
            NATIVE_SCRIPT_APPLICATION_SIGNAL_PHASE,
            native_script_application_signal_key(),
            NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET,
            move |world| {
                for signal in cursor.poll_world(world).into_iter().flatten() {
                    let callback = match signal {
                        ApplicationSignal::FocusGained => Callback::OnApplicationFocusGained,
                        ApplicationSignal::FocusLost => Callback::OnApplicationFocusLost,
                        ApplicationSignal::Quit => Callback::OnApplicationQuit,
                    };
                    run_native_application_signal(world, &signals, callback);
                }
            },
        );
    }

    /// Attach authored native Rust scripts on the startup world, once, at boot.
    ///
    /// Runs before the managed boot attach so the native single-owner attach
    /// claims its names first. A no-op when nothing was wired. Any attach failure
    /// is a hard boot error naming the failed scripts.
    pub(crate) fn run_native_boot_attach(app: &mut App) -> Result<(), String> {
        route_pending_native_scripts(&mut app.world)
    }

    pub(crate) fn route_pending_native_scripts(
        world: &mut acacia_ecs::World,
    ) -> Result<(), String> {
        let handle = match world.get_resource::<NativeScriptRegistryHandle>() {
            Some(handle) => handle.0.clone(),
            None => return Ok(()), // nothing wired
        };
        let report = attach_pending_native_scripts(world, &handle);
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
    /// so tooling can inspect registered script identities and fields without
    /// holding a world borrow.
    pub(crate) fn native_script_registry(app: &App) -> Option<Arc<NativeScriptRegistry>> {
        app.world
            .get_resource::<NativeScriptRegistryHandle>()
            .map(|handle| handle.0.clone())
    }

    /// The wired host-side native data registry for `app`, if a plugin exported
    /// the Rust manifest ABI.
    ///
    /// Returns a clone of the shared `Arc` owned by [`NativeDataRegistryHandle`]
    /// so editor tooling can inspect data identities and authored fields without
    /// holding a world borrow.
    pub(crate) fn native_data_registry(app: &App) -> Option<Arc<NativeDataRegistry>> {
        app.world
            .get_resource::<NativeDataRegistryHandle>()
            .map(|handle| handle.0.clone())
    }

    /// Build the resource-name allowlist declared script access resolves against.
    ///
    /// The engine keys resources by [`TypeId`](std::any::TypeId) alone and has no
    /// resource-name registry, so this is the one honest source of "which resource
    /// does this name mean": a curated set of the engine's script-facing resources,
    /// each registered under its canonical name with its real `TypeId`. A declared
    /// resource name that is not here is a hard load error. Access is limited
    /// to this known set, which grows as more resources are exposed. (No
    /// per-resource engine change: the runtime, which can name every engine
    /// resource, populates the set here.)
    pub(super) fn build_resource_access_registry() -> ResourceAccessRegistry {
        let mut resources = ResourceAccessRegistry::new();
        // Engine frame time - the canonical script-facing resource (a script reads
        // it for delta/elapsed via `cx.resource::<TimeResource>()`).
        resources.register::<TimeResource>();
        resources.register::<acacia_app::AppExit>();
        #[cfg(feature = "acacia-rendering")]
        resources.register::<acacia_gpu::GraphicsRuntimeInfo>();
        // Framebuffer size in physical pixels, so a script can size content to the
        // window it actually got. Only the 2D render package and the editor
        // viewport insert it, so in a graph without them the name resolves and the
        // resource is simply absent - `cx.resource` reads back `None`.
        #[cfg(feature = "acacia-rendering")]
        resources.register::<acacia_render::ScreenSize>();
        // Input state, when the input package is in the graph.
        #[cfg(feature = "acacia-input")]
        resources.register::<acacia_input::InputResource>();
        // The script-facing presentation surface, when the UI package is in the
        // graph: the queue a script writes commands into, and the snapshot the
        // frame publishes back. Neither exposes a document, a node or a style,
        // so a script reaching the UI reaches exactly these two names.
        #[cfg(feature = "acacia-ui")]
        {
            resources.register::<acacia_ui::script::UiPresentationCommands>();
            resources.register::<acacia_ui::script::UiPresentationSnapshot>();
        }
        #[cfg(feature = "acacia-audio")]
        {
            resources.register::<acacia_audio::AudioState>();
            resources.register::<acacia_audio::AudioMixer>();
            resources.register::<acacia_audio::AudioEvents>();
            resources.register::<acacia_audio::BeatClock>();
            resources.register::<acacia_audio::AudioClock>();
            resources.register::<acacia_audio::AudioConfig>();
        }
        resources
    }

    /// Build the event-name allowlist declared script access resolves against,
    /// and that `cx.events::<E>()` reads through.
    ///
    /// The event twin of [`build_resource_access_registry`], for the same reason:
    /// the engine keys event streams by [`TypeId`](std::any::TypeId) alone, so
    /// this is the one honest source of "which stream does this name mean". Each
    /// entry is registered here, in the host, so it carries the host's real
    /// `TypeId` and a host-instantiated reader. A declared event name that is not
    /// here is a hard load error.
    ///
    /// The set is the physics contact streams - the events gameplay code actually
    /// reacts to - gated on the physics packages being in the graph. Exposing a
    /// further event is one `register` line.
    pub(super) fn build_event_access_registry() -> EventAccessRegistry {
        // Unlike the resource set there is no unconditional entry, so with no
        // physics package in the graph nothing registers and the binding is only
        // read.
        #[allow(unused_mut)]
        let mut events = EventAccessRegistry::new();
        #[cfg(feature = "acacia-audio")]
        events.register::<acacia_audio::AudioNotice>();
        #[cfg(feature = "acacia-physics3d")]
        {
            events.register::<acacia_physics3d::events::CollisionEvent3D>();
            events.register::<acacia_physics3d::events::TriggerEvent3D>();
            events.register::<acacia_physics3d::events::JointBrokenEvent3D>();
        }
        #[cfg(feature = "acacia-physics2d")]
        {
            events.register::<acacia_physics2d::events::CollisionEvent2D>();
            events.register::<acacia_physics2d::events::TriggerEvent2D>();
        }
        // Semantic UI actions, when the UI package is in the graph. The stream
        // is published before any script's `Update`, so a script reacts to the
        // click on the frame it happened.
        #[cfg(feature = "acacia-ui")]
        events.register::<acacia_ui::script::UiActionEvent>();
        events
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
    ///
    /// This covers the managed-first boot order only - it is a snapshot taken
    /// here, so a C# script registering later is not in it. That direction is
    /// covered by the [`NativeScriptClaims`] resource this wiring publishes,
    /// which the managed registration path checks against.
    #[cfg(feature = "scripting")]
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

    #[cfg(not(feature = "scripting"))]
    fn build_foreign_claims(_app: &App) -> ForeignClaimTable {
        ForeignClaimTable::new()
    }
}

#[cfg(feature = "native-plugin-dylib")]
pub(crate) use wiring::plugin_bears_scripts;
pub(crate) use wiring::{
    native_data_registry, native_script_registry, route_pending_native_scripts,
    run_native_boot_attach, wire_native_rust_scripts,
};

pub struct NativeScriptHost;

impl NativeScriptHost {
    #[cfg(feature = "native-plugin-dylib")]
    pub fn plugin_bears_scripts(app: &acacia_app::App, library: &str) -> bool {
        plugin_bears_scripts(app, library)
    }

    pub fn wire(app: &mut acacia_app::App, embedded_plugins: &[String]) -> Result<(), String> {
        wire_native_rust_scripts(app, embedded_plugins)
    }

    pub fn attach_authored(app: &mut acacia_app::App) -> Result<(), String> {
        run_native_boot_attach(app)
    }

    pub fn registry(
        app: &acacia_app::App,
    ) -> Option<std::sync::Arc<acacia_script_rs::NativeScriptRegistry>> {
        native_script_registry(app)
    }

    pub fn data_registry(
        app: &acacia_app::App,
    ) -> Option<std::sync::Arc<acacia_script_rs::NativeDataRegistry>> {
        native_data_registry(app)
    }
}

#[cfg(test)]
#[path = "tests/rust_scripts/mod.rs"]
mod tests;
