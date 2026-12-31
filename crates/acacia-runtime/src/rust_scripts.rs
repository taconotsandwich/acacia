//! Boot wiring for native Rust scripts.
//!
//! A project's `#[script]` and `#[data]` types are compiled into the same cargo
//! graph as this runtime, so the derive-emitted record builders are already
//! linked into this binary by the time boot runs. There is no boundary to probe
//! across and no manifest pointer to read: this module walks those linked-in
//! record slices, registers what they build into the host-side script and data
//! registries, exposes both, mints an ECS blob column per script type, and
//! installs the three lifecycle runners plus the despawn-teardown observer when
//! scripts are present.
//!
//! # Where boot calls in
//!
//! - [`wire_native_rust_scripts`] runs once in `project_boot`, before any script
//!   name is routed, so every registered type owns its column first.
//! - [`route_pending_native_scripts`] is called first by the shared script
//!   routing pass. It removes each native name from `PendingScriptFields` before
//!   the managed router sees the remainder.
//! # Hot reload safety
//!
//! A script registered from this binary's own graph is never dlclose'd, so its
//! thunks cannot dangle, which is the whole of the reload story now that no
//! plugin dylib carries a script payload symbol.
//!
//! The module exists only when the `acacia-script-rs` engine package is selected.

mod shutdown;

mod wiring {
    use std::sync::Arc;

    use acacia_app::App;
    use acacia_ecs::Resource;
    #[cfg(feature = "scripting")]
    use acacia_script_host::registry::ForeignClaim;
    use acacia_script_host::{
        access::EventAccessRegistry, access::ResourceAccessRegistry, access::resolve_script_access,
        attach::attach_pending_native_scripts, parallel::install_declared_script_nodes, registry::ForeignClaimTable,
        registry::NativeDataRegistry, registry::NativeScriptRegistry, registry::register_linked_native,
        runners::run_native_fixed_update, runners::run_native_late_update, runners::run_native_update,
        schedule::NATIVE_SCRIPT_FIXED_UPDATE_PHASE, schedule::NATIVE_SCRIPT_LATE_UPDATE_PHASE,
        schedule::NATIVE_SCRIPT_UPDATE_PHASE, schedule::native_script_fixed_update_key,
        schedule::native_script_late_update_key, schedule::native_script_update_key,
        storage::register_script_components, teardown::install_native_script_teardown_observer,
        transitions::install_native_script_activity_observer,
    };
    use acacia_script_time::schedule_sets::{
        NATIVE_SCRIPTS_FIXED_UPDATE_SET, NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET,
    };
    use acacia_script_time::time::install_script_time;
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::ScriptTypeMap;
    use {acacia_script_fields::ScriptReferenceFieldRegistry, acacia_scripting_core::NativeScriptClaims};

    /// Install-once guard and shared owner of the host-side registry.
    ///
    /// Its presence in the world means the native systems are already installed,
    /// so [`wire_native_rust_scripts`] is idempotent. It also *owns* the
    /// `Arc<NativeScriptRegistry>` for the process, keeping it alive for the four
    /// runner closures and the teardown and activity observers that each hold a
    /// clone.
    struct NativeScriptRegistryHandle(Arc<NativeScriptRegistry>);
    impl Resource for NativeScriptRegistryHandle {}

    /// Linked Rust `#[project_settings("key")]` claims wired into this world.
    pub(crate) struct NativeProjectSettingsClaims(pub(crate) Vec<acacia_app::RustProjectSettingsClaim<'static>>);
    impl Resource for NativeProjectSettingsClaims {}

    /// Install-once guard and shared owner of the native data-type registry.
    ///
    /// Any registered Rust type installs this resource, including a graph that
    /// declares data types but no scripts. In that case no script registry or
    /// schedule node is installed, preserving zero per-frame cost.
    struct NativeDataRegistryHandle(Arc<NativeDataRegistry>);
    impl Resource for NativeDataRegistryHandle {}

    /// Wire every native Rust script and data type linked into this binary into
    /// `app` (install-once).
    ///
    /// Registers this binary's own record slices into paired script and data
    /// registries (all-or-nothing - a malformed record, a duplicate, or an
    /// identity collision returns a hard error naming the offending type),
    /// exposes the data registry, and, when scripts exist, mints ECS blob
    /// columns and installs the lifecycle systems plus teardown observer. A
    /// no-op when the graph declares neither kind, or when already wired.
    pub(crate) fn wire_native_rust_scripts(app: &mut App) -> Result<(), super::NativeScriptHostError> {
        // Install-once: a second call is a no-op.
        if app.world.get_resource::<NativeDataRegistryHandle>().is_some() {
            return Ok(());
        }

        // Cross-language collision seam: every C# script id already claimed.
        let foreign = build_foreign_claims(app);

        // Register both linked-in sections into paired script and data
        // registries. All-or-nothing: on any error nothing is installed (the
        // local registries are dropped) and boot fails naming the offending
        // type.
        let mut registry = NativeScriptRegistry::new();
        let mut data_registry = NativeDataRegistry::new();
        register_linked_native(&mut registry, &mut data_registry, Some(&foreign))
            .map_err(super::NativeScriptHostError::Registration)?;

        // Boot's one statement about what the record slices actually carried
        // into this binary, before the empty graph returns. A release host
        // embeds its plugin with no symbol left to probe from outside, so this
        // is the only channel that separates "the plugin's scripts are linked
        // in" from "the linker dropped them": both boot fine and both return
        // `Ok`, and only the count tells them apart.
        report_wired_native_types(&registry, &data_registry);

        register_linked_zone_schemas(app)?;
        app.world.insert_resource(NativeProjectSettingsClaims(
            acacia_script_host::collect_linked_project_settings_claims(),
        ));

        if registry.is_empty() && data_registry.is_empty() {
            return Ok(()); // this graph declares no Rust scripts or data types
        }

        install_registries(app, registry, data_registry)
    }

    /// Engine crates whose own plugins register their `#[derive(ZoneOverride)]`
    /// schemas only when that engine package is active in `RuntimeConfig`.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    const ENGINE_ZONE_SCHEMA_OWNERS: &[&str] = &[
        "acacia-post",
        "acacia-material",
        "acacia-render3d",
        "acacia-environment",
        "acacia-audio-spatial",
    ];

    fn register_linked_zone_schemas(app: &mut App) -> Result<(), super::NativeScriptHostError> {
        let schemas = acacia_scripting_core::zone_schema_records::collect_zone_schemas()
            .map_err(super::NativeScriptHostError::ZoneSchemaCollect)?;
        register_zone_declarations(app, schemas)
    }

    pub(super) fn register_zone_declarations(
        app: &mut App,
        schemas: Vec<acacia_scripting_core::zone_schema_records::ZoneSchemaDeclaration>,
    ) -> Result<(), super::NativeScriptHostError> {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        let _ = (&*app, schemas);
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            let user_schemas: Vec<_> = schemas
                .into_iter()
                .filter(|record| !ENGINE_ZONE_SCHEMA_OWNERS.contains(&record.owner.as_str()))
                .collect();
            if user_schemas.is_empty() {
                return Ok(());
            }
            acacia_zone::engine::install_zones(&mut app.world);
            let registry = app.world.resource::<acacia_zone::ZoneOverrideRegistry>().clone();
            acacia_zone::engine::register_zone_schema_records(&registry, "native:rust", &user_schemas)
                .map_err(super::NativeScriptHostError::ZoneSchemaRegister)?;
        }
        Ok(())
    }

    /// Log what the linked-in record slices registered: one line per kind,
    /// naming every type, so an outside observer reads the wired set rather
    /// than inferring it from later behaviour.
    fn report_wired_native_types(scripts: &NativeScriptRegistry, data: &NativeDataRegistry) {
        tracing::info!(
            "wired {} native Rust script(s){}",
            scripts.len(),
            type_name_suffix(scripts.iter().map(|entry| entry.name().as_str()))
        );
        tracing::info!(
            "wired {} native Rust data type(s){}",
            data.len(),
            type_name_suffix(data.iter().map(|entry| entry.name().as_str()))
        );
    }

    /// `": a::B, a::C"` for a non-empty set of names and `""` for none, so a
    /// zero line never trails a bare colon. Sorted, because both registries are
    /// keyed by hash id and iterate in unspecified order.
    fn type_name_suffix<'a>(names: impl Iterator<Item = &'a str>) -> String {
        let mut names: Vec<&str> = names.collect();
        if names.is_empty() {
            return String::new();
        }
        names.sort_unstable();
        format!(": {}", names.join(", "))
    }

    /// Install the two already-registered registries into `app`.
    ///
    /// Kept separate from registration so the install is one transactional path
    /// whatever populated the registries.
    pub(super) fn install_registries(
        app: &mut App,
        mut registry: NativeScriptRegistry,
        data_registry: NativeDataRegistry,
    ) -> Result<(), super::NativeScriptHostError> {
        acacia_node::plugin::SceneAssetReferences::register(&mut app.world, crate::scene_assets::collect);
        let data_handle = Arc::new(data_registry);

        // A data-only graph still publishes its registry for editor inspection,
        // but installs no script scheduling, columns, clock or teardown observer.
        if registry.is_empty() {
            app.world.insert_resource(NativeDataRegistryHandle(data_handle));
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

        let native_reference_fields = registry
            .script_reference_fields()
            .map_err(super::NativeScriptHostError::ReferenceMetadata)?;
        let mut reference_fields = app
            .world
            .get_resource::<ScriptReferenceFieldRegistry>()
            .map(|reference_fields| reference_fields.clone())
            .unwrap_or_default();
        reference_fields
            .merge(&native_reference_fields)
            .map_err(super::NativeScriptHostError::ReferenceRegistry)?;

        // Mint one dynamic ECS blob column per script type (host issues the ids).
        register_script_components(&mut app.world, &mut registry)
            .map_err(super::NativeScriptHostError::ComponentRegistration)?;

        // Install the script-facing resource allowlist. Its accessors are
        // instantiated *here*, in the host binary, which is what lets a script in a
        // plugin dylib reach a resource at all: the plugin's own `TypeId` for a
        // resource is a different number from the host's, so a script resolves by
        // canonical name and calls the host's accessor. The same table gates
        // declared access below, so a declaration and the runtime reach cannot
        // disagree.
        registry.set_resource_access(
            app.world
                .get_resource::<super::ApplicationScriptResources>()
                .map(|resources| resources.0.clone())
                .unwrap_or_else(build_resource_access_registry),
        );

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
        resolve_script_access(&app.world, &mut registry).map_err(super::NativeScriptHostError::AccessResolution)?;
        app.world.insert_resource(reference_fields);

        // Install the script clock before any script node: a script reads frame
        // time as `cx.delta_time()` / `cx.resource::<Time>()`, and this is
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
            tracing::debug!("installed {declared_nodes} declared native Rust-script parallel node(s)");
        }

        // Share the finished registry (Send + Sync via its fn-pointer thunks) into
        // the teardown and activity observers, the method tables and the three
        // lifecycle runners.
        let handle = Arc::new(registry);
        #[cfg(feature = "acacia-networking")]
        app.world.insert_resource(
            acacia_net::replication::script::NativeScriptReplication::new(handle.clone())
                .map_err(super::NativeScriptHostError::Replication)?,
        );
        install_native_script_teardown_observer(&mut app.world, handle.clone());
        install_native_script_activity_observer(&mut app.world, handle.clone());
        acacia_script_host::methods::install_native_script_methods(&mut app.world, handle.clone());
        #[cfg(feature = "acacia-ui")]
        acacia_script_host::ui::install_ui_listener_host(&mut app.world, handle.clone());
        install_lifecycle_systems(app, &handle);
        acacia_script_host::behavior::install_behavior_systems(&mut app.schedule, handle.clone());
        // The checkpoints animators queue, shared with the managed host's.
        #[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
        acacia_animation_core::engine::checkpoints::install(app);

        // Keep the registry alive for the process and mark wiring done.
        app.world.insert_resource(NativeScriptRegistryHandle(handle));
        app.world.insert_resource(NativeDataRegistryHandle(data_handle));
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

        app.schedule.configure_set_order(
            NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
            NATIVE_SCRIPTS_FIXED_UPDATE_SET,
            "AnimEvaluate",
        );
        app.schedule.configure_set_order(
            NATIVE_SCRIPT_LATE_UPDATE_PHASE,
            NATIVE_SCRIPTS_LATE_UPDATE_SET,
            "AnimEvaluate",
        );
        app.schedule.upsert_exclusive_system(
            acacia_ecs::Phase::EarlyUpdate,
            acacia_ecs::ScheduleNodeKey::new(u64::from_be_bytes(*b"ACEVTSYN"), 0),
            "engine_event_sync",
            acacia_events::EngineEventQueue::sync_ecs_events,
        );
        super::shutdown::install_application_lifecycle(app);
    }

    /// Attach authored native Rust scripts on the startup world, once, at boot.
    ///
    /// Runs before the managed boot attach so the native single-owner attach
    /// claims its names first. A no-op when nothing was wired. Any attach failure
    /// is a hard boot error naming the failed scripts.
    pub(crate) fn run_native_boot_attach(app: &mut App) -> Result<(), super::NativeScriptHostError> {
        route_pending_native_scripts(&mut app.world)
    }

    pub(crate) fn route_pending_native_scripts(
        world: &mut acacia_ecs::World,
    ) -> Result<(), super::NativeScriptHostError> {
        let handle = match world.get_resource::<NativeScriptRegistryHandle>() {
            Some(handle) => handle.0.clone(),
            None => return Ok(()), // nothing wired
        };
        let report = attach_pending_native_scripts(world, &handle);
        if report.failed() > 0 {
            let details = report
                .failures
                .iter()
                .map(|failure| format!("{} on entity {:?}: {:?}", failure.script, failure.entity, failure.error))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(super::NativeScriptHostError::AttachFailed {
                count: report.failed(),
                details,
            });
        }
        Ok(())
    }

    /// The wired host-side native script registry for `app`, if any was wired.
    ///
    /// Returns a clone of the shared `Arc` owned by [`NativeScriptRegistryHandle`]
    /// so tooling can inspect registered script identities and fields without
    /// holding a world borrow.
    pub(crate) fn native_script_registry(app: &App) -> Option<Arc<NativeScriptRegistry>> {
        native_script_registry_for_world(&app.world)
    }

    pub(crate) fn native_script_registry_for_world(world: &acacia_ecs::World) -> Option<Arc<NativeScriptRegistry>> {
        world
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
        native_data_registry_for_world(&app.world)
    }

    pub(crate) fn native_data_registry_for_world(world: &acacia_ecs::World) -> Option<Arc<NativeDataRegistry>> {
        world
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
        resources.register::<acacia_app::AppExit>();
        resources.register::<acacia_app::FrameDemand>();
        resources.register::<acacia_app::LaunchValues>();
        resources.register::<acacia_app::PlayerSettings>();
        resources.register::<acacia_app::Time>();
        resources.register::<acacia_ecs::FixedTimestep>();
        resources.register::<acacia_ecs::TagRegistry>();
        // Zone queries, layer names and the bindings of a script's own
        // override types.
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            resources.register::<acacia_zone::Zones>();
            resources.register::<acacia_zone::ZoneOverrideRegistry>();
        }
        #[cfg(feature = "acacia-networking")]
        {
            resources.register::<acacia_net::NetSession>();
            resources.register::<acacia_net::interest::InterestTracker>();
            resources.register::<acacia_net::replication::ReplicationBridgeSession>();
            resources.register::<acacia_net::replication::NetworkEntityRegistry>();
            resources.register::<acacia_net::replication::NetworkEntityMappings>();
            resources.register::<acacia_net::replication::ReplicationStatus>();
            resources.register::<acacia_net::replication::NetworkScriptCommands>();
            resources.register::<acacia_net::replication::NetworkClock>();
            resources.register::<acacia_net::replication::ScriptInputProgress>();
            resources.register::<acacia_net::rpc::ScriptRpcExecution>();
            resources.register::<acacia_net::replication::script::NativeScriptReplication>();
            resources.register::<acacia_net::rpc::ScriptRpcInbox>();
            resources.register::<acacia_net::rpc::RpcContext>();
            resources.register::<acacia_script_host::lifecycle::NativeScriptStates>();
        }
        #[cfg(feature = "acacia-http-server")]
        resources.register::<acacia_http_server::HttpServer>();
        #[cfg(feature = "acacia-rendering")]
        {
            resources.register::<acacia_gpu::GraphicsRuntimeInfo>();
            resources.register::<acacia_gpu::RuntimeTextureRegistry>();
            resources.register::<acacia_gpu::RenderTextureRegistry>();
            resources.register::<acacia_gpu::ReadbackRegistry>();
            resources.register::<acacia_render::ScreenCaptureRequests>();
        }
        // What a Rust script's `ComputeShader`, `ComputeBuffer` and
        // `AsyncGpuReadback` reach by name: the compute registries and
        // dispatch queue, for a new shader the device, its module store and
        // the baked shader library, and for a buffer readback the device and
        // the store of GPU buffers.
        #[cfg(feature = "acacia-compute")]
        {
            resources.register::<acacia_gpu::ComputeShaderRegistry>();
            resources.register::<acacia_gpu::ComputeBufferRegistry>();
            resources.register::<acacia_gpu::ComputeDispatchQueue>();
            resources.register::<acacia_gpu::BufferReadbackQueue>();
            resources.register::<acacia_gpu::TextureReadbackQueue>();
            resources.register::<acacia_gpu::BufferStore>();
            resources.register::<acacia_gpu::ShaderModuleStore>();
            resources.register::<acacia_shader::ShaderVariantCache>();
        }
        // Framebuffer size in physical pixels, so a script can size content to the
        // window it actually got. Only the 2D render package and the editor
        // viewport insert it, so in a graph without them the name resolves and the
        // resource is simply absent - `cx.resource` reads back `None`.
        #[cfg(feature = "acacia-rendering")]
        resources.register::<acacia_render::ScreenSize>();
        // The options a game's settings menu writes: render scale, sample count,
        // brightness, the color vision filter, the anti-aliasing mode and the
        // shadow settings.
        #[cfg(feature = "acacia-rendering")]
        {
            resources.register::<acacia_gpu::GpuDevice>();
            resources.register::<acacia_render::Graphics>();
            resources.register::<acacia_render::RenderTargetSettings>();
            resources.register::<acacia_render::CameraRenderers>();
            resources.register::<acacia_render::ViewHistoryStore>();
            resources.register::<acacia_render::settings::AcaciaRenderPipelineAsset>();
            resources.register::<acacia_render::render_texture_asset::AssetTargets>();
            resources.register::<acacia_render::engine::GraphicsBlitQueue>();
            resources.register::<acacia_render::ColorVision>();
        }
        #[cfg(feature = "acacia-rendering2d")]
        {
            resources.register::<acacia_render2d::PixelsPerUnit>();
            resources.register::<acacia_render2d::engine::PixelPerfectDefaults>();
        }
        #[cfg(feature = "acacia-post")]
        resources.register::<acacia_post::AntiAliasing>();
        #[cfg(feature = "acacia-rendering3d")]
        {
            resources.register::<acacia_light3d::Shadows>();
            resources.register::<acacia_light3d::ReflectionProbeRequests>();
        }
        #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
        {
            resources.register::<acacia_gizmos::GizmoConfig>();
            resources.register::<acacia_gizmos::Gizmos2D>();
            resources.register::<acacia_gizmos::Gizmos3D>();
        }
        // Input and cursor state, when the input package is in the graph.
        #[cfg(feature = "acacia-input")]
        {
            resources.register::<acacia_input::Input>();
            resources.register::<acacia_input::CursorState>();
        }
        // What a Rust script's `Window` reads and writes: the window list, the
        // main window's state, each window's input this frame, the queue the
        // backend drains, what the pointer can do, and the monitors a window
        // can be moved to.
        #[cfg(feature = "acacia-window")]
        {
            resources.register::<acacia_window::Windows>();
            resources.register::<acacia_window::WindowState>();
            resources.register::<acacia_window::WindowInputFrames>();
            resources.register::<acacia_window::WindowCommands>();
            resources.register::<acacia_window::WindowFileDialogs>();
            resources.register::<acacia_window::WindowIcons>();
            resources.register::<acacia_window::PointerCapabilities>();
            resources.register::<acacia_window::Monitors>();
        }
        // The reader's UI text scale and reduced motion, which a game's
        // options menu reads and sets.
        #[cfg(feature = "acacia-ui")]
        resources.register::<acacia_ui_mount::UIMediaPreferences>();
        #[cfg(feature = "acacia-audio")]
        {
            resources.register::<acacia_audio::Audio>();
            resources.register::<acacia_audio::AudioMixer>();
            resources.register::<acacia_audio::AudioEvents>();
            resources.register::<acacia_audio::BeatClock>();
            resources.register::<acacia_audio::AudioClock>();
            resources.register::<acacia_audio::AudioMixerSettings>();
            resources.register::<acacia_audio::AudioInput>();
            resources.register::<acacia_audio::AudioDevices>();
        }
        #[cfg(feature = "acacia-video")]
        resources.register::<acacia_video::VideoState>();
        #[cfg(feature = "acacia-tweening")]
        resources.register::<acacia_tween::Tween>();
        #[cfg(feature = "acacia-water")]
        resources.register::<acacia_water::Water>();
        // `Terrain3D::release_tile` frees the released tile's GPU slot through
        // the queue the terrain render plugin installs.
        #[cfg(feature = "acacia-terrain3d")]
        resources.register::<acacia_terrain_runtime::TerrainGpuReleaseQueue>();
        // What a Rust script's `Rigidbody3D` and `Rigidbody2D` calls reach,
        // the body in its physics world and the forces queued for its next
        // step, and the motions its character controller calls queue; and
        // what `Physics3D` and `Physics2D` reach besides: gravity, the
        // trigger rule of queries and 3D debug drawing.
        #[cfg(feature = "acacia-physics3d")]
        {
            resources.register::<acacia_physics3d::PhysicsWorld3D>();
            resources.register::<acacia_physics3d::ForceBuffer3D>();
            resources.register::<acacia_physics_core::CharacterMotionBuffer3D>();
            resources.register::<acacia_physics3d::PhysicsSettings3D>();
            resources.register::<acacia_physics3d::PhysicsDebugConfig>();
        }
        // The material layouts a `MaterialOverrides` call checks its key
        // against, the runtime mesh registry `RuntimeMesh` owns slots in, and
        // the 3D camera resources `Camera3D` script calls reach.
        #[cfg(feature = "acacia-rendering3d")]
        {
            resources.register::<acacia_render3d::engine::MaterialBindingLayouts>();
            resources.register::<acacia_render3d::RuntimeMeshRegistry>();
            resources.register::<acacia_render3d::CameraOverlayStack>();
            resources.register::<acacia_render3d::AutomaticExposure>();
            resources.register::<acacia_render3d::ExclusiveCamera3D>();
        }
        // The checkpoint store animators queue into.
        #[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
        resources.register::<acacia_animation_core::AnimationCheckpoints>();
        #[cfg(feature = "acacia-physics2d")]
        {
            resources.register::<acacia_physics2d::resources::PhysicsWorlds2D>();
            resources.register::<acacia_physics2d::resources::ForceBuffer2D>();
            resources.register::<acacia_physics_core::CharacterMotionBuffer2D>();
            resources.register::<acacia_physics2d::PhysicsSettings2D>();
        }
        resources
    }

    /// Build the event-name allowlist declared script access resolves against,
    /// and that `Events::read::<E>(cx)` reads through.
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
        let mut events = EventAccessRegistry::new();
        events.register::<acacia_events::EngineEvent>();
        events.register::<acacia_app::app::ApplicationQuitEvent>();
        events.register::<acacia_app::app::ApplicationFocusEvent>();
        #[cfg(feature = "acacia-input")]
        {
            events.register::<acacia_input::InputDeviceChange>();
            #[cfg(feature = "input-maps")]
            {
                events.register::<acacia_input::ActionEvent>();
                events.register::<acacia_input::ControlSchemeChanged>();
                events.register::<acacia_input::InputUnpairedDeviceUse>();
                events.register::<acacia_input::InputRebindFinished>();
            }
        }
        #[cfg(feature = "acacia-window")]
        events.register::<acacia_window::MonitorsChangedEvent>();
        #[cfg(feature = "acacia-audio")]
        {
            events.register::<acacia_audio::AudioConcurrencyDecision>();
            events.register::<acacia_audio::engine::AudioMarkerCrossed>();
            events.register::<acacia_audio::AudioBeatEvent>();
            events.register::<acacia_audio::AudioBarEvent>();
            events.register::<acacia_audio::AudioSubdivisionEvent>();
            events.register::<acacia_audio::AudioProgrammerRequest>();
            events.register::<acacia_audio::AudioEventStopped>();
            events.register::<acacia_audio::AudioDeviceListChange>();
            events.register::<acacia_audio::AudioInputDeviceLost>();
            events.register::<acacia_audio::AudioInputPermissionChanged>();
            events.register::<acacia_audio::AudioOutputDeviceChanged>();
            events.register::<acacia_audio::AudioOutputDeviceFailed>();
            events.register::<acacia_audio::AudioSessionChange>();
        }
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
            events.register::<acacia_physics2d::events::JointBrokenEvent2D>();
        }
        #[cfg(feature = "acacia-tweening")]
        {
            events.register::<acacia_tween::TweenCompleted>();
            events.register::<acacia_tween::TweenTerminated>();
        }
        #[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
        events.register::<acacia_animation_core::AnimationTagEvent>();
        #[cfg(feature = "acacia-animation2d")]
        events.register::<acacia_animation2d::SpriteAnimatorFinishedEvent>();
        #[cfg(feature = "acacia-particles2d")]
        {
            events.register::<acacia_particles2d::ParticleDeathEvent2D>();
            events.register::<acacia_particles2d::ParticleCollisionEvent2D>();
            events.register::<acacia_particles2d::ParticleSystemFinishedEvent2D>();
        }
        #[cfg(feature = "acacia-particles3d")]
        {
            events.register::<acacia_particles3d::ParticleDeathEvent3D>();
            events.register::<acacia_particles3d::ParticleCollisionEvent3D>();
            events.register::<acacia_particles3d::ParticleSystemFinishedEvent3D>();
        }
        #[cfg(feature = "acacia-networking")]
        events.register::<acacia_net::core::net::NetEvent>();
        #[cfg(feature = "acacia-video")]
        events.register::<acacia_video::VideoEvent>();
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
    /// which is the exact space `register_records` checks a Rust id against.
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

pub(crate) use wiring::{
    NativeProjectSettingsClaims, native_data_registry, native_data_registry_for_world, native_script_registry,
    native_script_registry_for_world, route_pending_native_scripts, run_native_boot_attach, wire_native_rust_scripts,
};

/// Error exposing resources, wiring, or attaching native Rust scripts.
#[derive(Debug, thiserror::Error)]
pub enum NativeScriptHostError {
    #[error("script resources must be exposed before native scripts are wired")]
    ResourcesAlreadyWired,
    #[error("script resource '{name}' already exposes a different host type")]
    ResourceTypeConflict { name: &'static str },
    #[error("invalid native Rust-script registration: {0}")]
    Registration(#[source] acacia_script_host::registry::RegistryError),
    #[error("invalid native Rust zone override schema: {0}")]
    ZoneSchemaCollect(#[source] acacia_scripting_core::zone_schema_records::ZoneSchemaError),
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    #[error("invalid native Rust zone override registration: {0}")]
    ZoneSchemaRegister(#[source] acacia_zone::ZoneError),
    #[error("native Rust-script reference metadata is invalid: {0}")]
    ReferenceMetadata(#[source] acacia_script_host::registry::ScriptReferenceFieldError),
    #[error("native Rust-script reference metadata is invalid: {0}")]
    ReferenceRegistry(#[source] acacia_script_fields::ScriptReferenceRegistryError),
    #[error("failed to register native Rust-script components: {0}")]
    ComponentRegistration(#[source] acacia_script_host::storage::ScriptStorageError),
    #[error("failed to resolve native Rust-script declared access: {0}")]
    AccessResolution(#[source] acacia_script_host::access::AccessResolveError),
    #[cfg(feature = "acacia-networking")]
    #[error("{0}")]
    Replication(#[source] acacia_net::replication::script::NativeScriptReplicationError),
    #[error("failed to attach {count} authored native Rust script(s): {details}")]
    AttachFailed { count: usize, details: String },
}

pub struct NativeScriptHost;

struct ApplicationScriptResources(acacia_script_host::access::ResourceAccessRegistry);
impl acacia_ecs::Resource for ApplicationScriptResources {}

impl NativeScriptHost {
    /// Expose an application service to scripts in this app. Call before
    /// `wire`, normally from a linked application plugin. Inserting the service
    /// value remains the application's responsibility.
    pub fn expose_resource<R: acacia_ecs::Resource>(app: &mut acacia_app::App) -> Result<(), NativeScriptHostError> {
        if Self::data_registry(app).is_some() {
            return Err(NativeScriptHostError::ResourcesAlreadyWired);
        }
        if app.world.get_resource::<ApplicationScriptResources>().is_none() {
            app.add_resource(ApplicationScriptResources(wiring::build_resource_access_registry()));
        }
        let resources = &mut app.world.resource_mut::<ApplicationScriptResources>().0;
        let name = acacia_script_host::access::resource_name::<R>();
        if let Some(existing) = resources.resolve(name) {
            if existing.type_id() != std::any::TypeId::of::<R>() {
                return Err(NativeScriptHostError::ResourceTypeConflict { name });
            }
            return Ok(());
        }
        resources.register::<R>();
        Ok(())
    }

    /// Wire this binary's linked-in Rust scripts and data types into `app`.
    pub fn wire(app: &mut acacia_app::App) -> Result<(), NativeScriptHostError> {
        wire_native_rust_scripts(app)
    }

    pub fn attach_authored(app: &mut acacia_app::App) -> Result<(), NativeScriptHostError> {
        run_native_boot_attach(app)
    }

    pub fn registry(
        app: &acacia_app::App,
    ) -> Option<std::sync::Arc<acacia_script_host::registry::NativeScriptRegistry>> {
        native_script_registry(app)
    }

    pub fn data_registry(
        app: &acacia_app::App,
    ) -> Option<std::sync::Arc<acacia_script_host::registry::NativeDataRegistry>> {
        native_data_registry(app)
    }
}

#[cfg(test)]
#[path = "tests/rust_scripts/mod.rs"]
mod tests;
