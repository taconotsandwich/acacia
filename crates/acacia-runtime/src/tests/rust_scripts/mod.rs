//! End-to-end tests for native Rust-script boot wiring.
//!
//! A project's Rust scripts are compiled into the same binary as the runtime, so
//! these drive the real thing without a plugin in sight: the [`fixtures`] module
//! declares `#[script]` and `#[data]` types whose derive-emitted record builders
//! land in this test binary's own registration slices, and the wiring functions
//! boot calls walk exactly those slices. The fixtures bump process-global
//! observations in their callbacks, so a rising update count proves the installed
//! lifecycle node reached the script and a rising destroy count proves the
//! teardown observer fired on despawn.
//!
//! Gated on `scripting-rs`: without the feature the whole subsystem is stubbed
//! out and there is nothing to exercise.
//!
//! Every wiring call registers all of [`fixtures`] at once - the slices belong to
//! the binary, not to a test - so a test authors only the scripts it asserts on.
//! Tests that assert exact observation values take [`fixtures::lock_fixtures`]
//! against each other, since those statics are shared by the whole process.

mod assets;
#[cfg(all(
    feature = "acacia-audio",
    feature = "audio-convolution",
    feature = "dimension-2d",
    feature = "dimension-3d",
    feature = "test-support"
))]
mod audio;
mod behaviors;
#[cfg(all(feature = "project-tests", not(feature = "native-plugin-embedded")))]
mod boot_hook;
mod data;
mod event_send;
#[cfg(feature = "acacia-physics3d")]
mod events;
mod exit;
mod faults;
mod fixtures;
mod instances;
mod launch_values;
mod lifecycle;
mod registry;
#[cfg(any(feature = "acacia-physics3d", feature = "acacia-terrain3d"))]
mod requirements;
mod resources;
mod scene_readiness;
mod script_renames;
mod shutdown;
#[cfg(all(feature = "acacia-tweening", feature = "dimension-3d"))]
mod tween;
mod ui;
#[cfg(feature = "acacia-ui")]
mod ui_plugin;
#[cfg(feature = "acacia-water")]
mod water;
mod world_queries;

#[cfg(feature = "acacia-rendering")]
use std::any::TypeId;
use std::time::Duration;

use acacia_app::{App, MinimalPlugins, Time};
use acacia_binary::Value;
use acacia_script_fields::PendingScriptFields;

use self::fixtures::{TICKER, TRAIL};
use super::{run_native_boot_attach, wire_native_rust_scripts};

#[cfg(feature = "acacia-rendering")]
#[test]
fn declared_scripts_can_read_the_immutable_graphics_snapshot() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources
            .resolve(acacia_gpu::GraphicsRuntimeInfo::RESOURCE_NAME)
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_gpu::GraphicsRuntimeInfo>())
    );
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn rendering_scripts_reach_the_texture_registries_by_their_bare_type_names() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources
            .resolve("RuntimeTextureRegistry")
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_gpu::RuntimeTextureRegistry>())
    );
    assert_eq!(
        resources
            .resolve("RuntimeRenderTextureRegistry")
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_gpu::RuntimeRenderTextureRegistry>())
    );
    assert_eq!(
        resources
            .resolve("GraphicsBlitQueue")
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_render::engine::GraphicsBlitQueue>())
    );
    assert_eq!(
        resources.resolve("ReadbackRegistry").map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_gpu::ReadbackRegistry>())
    );
    assert_eq!(
        resources
            .resolve("ScreenCaptureRequests")
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_render::ScreenCaptureRequests>())
    );
}

/// `Graphics::device_limits` reads the device, so rendering alone gives it to
/// scripts. The stores that compute scripts fill need the compute package.
#[cfg(all(feature = "acacia-rendering", not(feature = "acacia-compute")))]
#[test]
fn without_compute_scripts_reach_the_gpu_device_but_no_compute_store() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources.resolve("GpuDevice").map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_gpu::GpuDevice>())
    );
    assert!(resources.resolve("BufferStore").is_none());
    assert!(resources.resolve("ShaderModuleStore").is_none());
}

/// A Rust script's `ComputeShader`, `ComputeBuffer` and `AsyncGpuReadback`
/// reach the compute registries, the dispatch queue, for a new shader the
/// device, its module store and the baked shader library, and for a buffer
/// readback the device and the store of GPU buffers, each by its bare type
/// name.
#[cfg(feature = "acacia-compute")]
#[test]
fn compute_scripts_reach_the_compute_resources_by_their_bare_type_names() {
    let resources = super::wiring::build_resource_access_registry();
    let expected = [
        (
            "ComputeShaderRegistry",
            TypeId::of::<acacia_gpu::ComputeShaderRegistry>(),
        ),
        (
            "ComputeBufferRegistry",
            TypeId::of::<acacia_gpu::ComputeBufferRegistry>(),
        ),
        ("ComputeDispatchQueue", TypeId::of::<acacia_gpu::ComputeDispatchQueue>()),
        ("BufferReadbackQueue", TypeId::of::<acacia_gpu::BufferReadbackQueue>()),
        ("TextureReadbackQueue", TypeId::of::<acacia_gpu::TextureReadbackQueue>()),
        ("GpuDevice", TypeId::of::<acacia_gpu::GpuDevice>()),
        ("BufferStore", TypeId::of::<acacia_gpu::BufferStore>()),
        ("ShaderModuleStore", TypeId::of::<acacia_gpu::ShaderModuleStore>()),
        ("ShaderVariantCache", TypeId::of::<acacia_shader::ShaderVariantCache>()),
    ];
    for (name, type_id) in expected {
        assert_eq!(
            resources.resolve(name).map(|accessor| accessor.type_id()),
            Some(type_id),
            "{name}"
        );
    }
}

/// A Rust script's `Cursor::set_cursor` reaches `CursorState` by its bare type
/// name when the input package is enabled.
#[cfg(feature = "acacia-input")]
#[test]
fn input_scripts_reach_cursor_state_by_its_bare_type_name() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources.resolve("CursorState").map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_input::CursorState>())
    );
}

/// A Rust script's `Window` reaches the window list, the main window's state,
/// the command queue, the pointer capabilities and the monitors, each by its
/// bare type name.
#[cfg(feature = "acacia-window")]
#[test]
fn window_scripts_reach_the_window_resources_by_their_bare_type_names() {
    let resources = super::wiring::build_resource_access_registry();
    let expected = [
        ("Windows", TypeId::of::<acacia_window::Windows>()),
        ("WindowState", TypeId::of::<acacia_window::WindowState>()),
        ("WindowCommands", TypeId::of::<acacia_window::WindowCommands>()),
        (
            "PointerCapabilities",
            TypeId::of::<acacia_window::PointerCapabilities>(),
        ),
        ("Monitors", TypeId::of::<acacia_window::Monitors>()),
    ];
    for (name, type_id) in expected {
        assert_eq!(
            resources.resolve(name).map(|accessor| accessor.type_id()),
            Some(type_id),
            "{name}"
        );
    }
}

/// `Terrain3D::release_tile` reaches the terrain render plugin's GPU release
/// queue by its bare type name.
#[cfg(feature = "acacia-terrain3d")]
#[test]
fn terrain_scripts_reach_the_gpu_release_queue_by_its_bare_type_name() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources
            .resolve("TerrainGpuReleaseQueue")
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_terrain_runtime::TerrainGpuReleaseQueue>())
    );
}

/// A script's `Rigidbody3D` and `CharacterController3D` calls reach the physics
/// world and the force and motion buffers by their bare type names.
#[cfg(feature = "acacia-physics3d")]
#[test]
fn physics_scripts_reach_the_3d_physics_world_force_and_motion_buffers_by_name() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources.resolve("PhysicsWorld3D").map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_physics3d::PhysicsWorld3D>())
    );
    assert_eq!(
        resources.resolve("ForceBuffer3D").map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_physics3d::ForceBuffer3D>())
    );
    assert_eq!(
        resources
            .resolve("CharacterMotionBuffer3D")
            .map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_physics_core::CharacterMotionBuffer3D>())
    );
}

/// A script's `Rigidbody2D` and `CharacterController2D` calls reach the physics
/// worlds and the force and motion buffers by their bare type names.
#[cfg(feature = "acacia-physics2d")]
#[test]
fn physics_scripts_reach_the_2d_physics_worlds_force_and_motion_buffers_by_name() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources.resolve("PhysicsWorlds2D").map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_physics2d::resources::PhysicsWorlds2D>())
    );
    assert_eq!(
        resources.resolve("ForceBuffer2D").map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_physics2d::resources::ForceBuffer2D>())
    );
    assert_eq!(
        resources
            .resolve("CharacterMotionBuffer2D")
            .map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_physics_core::CharacterMotionBuffer2D>())
    );
}

/// The name a script writes in `resource_read(..)` is the bare type name, and it
/// must resolve to the host's own `ScreenSize` id - the id the window and editor
/// viewport layers insert the resource under.
#[cfg(feature = "acacia-rendering")]
#[test]
fn declared_scripts_can_read_the_screen_size_by_its_bare_type_name() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources.resolve("ScreenSize").map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_render::ScreenSize>())
    );
}

/// An options menu script sets the player's color vision filter through the
/// `ColorVision` resource, named by its bare type name.
#[cfg(feature = "acacia-rendering")]
#[test]
fn declared_scripts_can_set_the_color_vision_filter_by_its_bare_type_name() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources.resolve("ColorVision").map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_render::ColorVision>())
    );
}

/// A script reads zone queries and binds its own override types through the
/// `Zones` and `ZoneOverrideRegistry` resources, named by their bare type names.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn declared_scripts_can_read_zones_and_the_zone_override_registry() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources.resolve("Zones").map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_zone::Zones>())
    );
    assert_eq!(
        resources
            .resolve("ZoneOverrideRegistry")
            .map(|accessor| accessor.type_id()),
        Some(std::any::TypeId::of::<acacia_zone::ZoneOverrideRegistry>())
    );
}

/// `Physics3D` reaches the physics world, its settings and the debug
/// configuration by their bare type names.
#[cfg(feature = "acacia-physics3d")]
#[test]
fn physics3d_scripts_reach_the_world_settings_and_debug_configuration() {
    let resources = super::wiring::build_resource_access_registry();
    let expected = [
        (
            "PhysicsWorld3D",
            std::any::TypeId::of::<acacia_physics3d::PhysicsWorld3D>(),
        ),
        (
            "PhysicsSettings3D",
            std::any::TypeId::of::<acacia_physics3d::PhysicsSettings3D>(),
        ),
        (
            "PhysicsDebugConfig",
            std::any::TypeId::of::<acacia_physics3d::PhysicsDebugConfig>(),
        ),
    ];
    for (name, type_id) in expected {
        assert_eq!(
            resources.resolve(name).map(|accessor| accessor.type_id()),
            Some(type_id),
            "{name}"
        );
    }
}

/// `Physics2D` reaches the physics worlds and their settings by their bare
/// type names.
#[cfg(feature = "acacia-physics2d")]
#[test]
fn physics2d_scripts_reach_the_worlds_and_settings() {
    let resources = super::wiring::build_resource_access_registry();
    let expected = [
        (
            "PhysicsWorlds2D",
            std::any::TypeId::of::<acacia_physics2d::PhysicsWorlds2D>(),
        ),
        (
            "PhysicsSettings2D",
            std::any::TypeId::of::<acacia_physics2d::PhysicsSettings2D>(),
        ),
    ];
    for (name, type_id) in expected {
        assert_eq!(
            resources.resolve(name).map(|accessor| accessor.type_id()),
            Some(type_id),
            "{name}"
        );
    }
}

/// A fresh app whose world can already resolve every declared name the linked
/// fixtures use - see [`fixtures::register_declared_components`] for why every
/// wiring test needs that, physics world or not.
fn fixture_app() -> App {
    let mut app = App::new();
    fixtures::register_declared_components(&mut app.world);
    app
}

/// Author `script` with `fields` on a fresh entity, exactly as a node loader
/// stages authored script fields, and return the entity.
fn author(app: &mut App, script: &str, fields: &[(String, Value)]) -> acacia_ecs::Entity {
    let entity = app.world.spawn();
    let table = fields.iter().cloned().collect::<acacia_binary::Table>();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_binary::binary_value::encode_table(&table).unwrap(),
        true,
    );
    app.world.add_component(entity, pending);
    entity
}

/// The full happy path: wire this binary's scripts, author a `Ticker`, attach it
/// at boot, tick it through the installed lifecycle node, and tear it down on
/// despawn - observing each step through the fixture's own counters.
#[test]
fn native_scripts_boot_attach_update_and_tear_down() {
    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();
    let mut app = fixture_app();

    // Wire: registers `Ticker`, mints its ECS column, installs the three
    // lifecycle systems + the teardown observer. No C# host here, so
    // ForeignClaims is empty.
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");

    PendingScriptFields::register(&mut app.world);
    let entity = author(&mut app, TICKER, &[]);

    // Boot attach claims the authored name and constructs the instance; no update
    // has run yet.
    run_native_boot_attach(&mut app).expect("boot attach should succeed");
    assert_eq!(fixtures::update_count(), 0, "attach alone must not run Update");

    // Each frame the installed Update node ticks the attached `Ticker`. The
    // first frame initializes the schedule (`run_once`); later frames just update.
    app.run_once();
    assert_eq!(
        fixtures::update_count(),
        1,
        "the wired Update system must tick the attached script once per frame"
    );
    app.update();
    assert_eq!(fixtures::update_count(), 2);

    // Despawn fires the teardown observer synchronously -> `Ticker::on_destroy`.
    assert_eq!(
        fixtures::destroy_count(),
        0,
        "OnDestroy must not have run before despawn"
    );
    assert!(app.world.despawn(entity), "the entity should despawn");
    assert_eq!(
        fixtures::destroy_count(),
        1,
        "the wired teardown observer must run OnDestroy on despawn"
    );
}

/// A game whose only scripting host is Rust still gets a live script clock.
///
/// This wires the native host by itself (no managed plugin anywhere) and requires
/// the clock to advance both in the world and in what the script reads back
/// through the host's name-keyed resource accessor.
#[test]
fn a_rust_only_script_host_drives_the_script_clock() {
    const FIRST: Duration = Duration::from_millis(20);
    const SECOND: Duration = Duration::from_millis(30);

    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();
    let mut app = fixture_app();
    // The engine clock; no scripting host of any kind.
    app.add_plugins(MinimalPlugins);

    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");
    assert!(
        app.world.get_resource::<Time>().is_some(),
        "wiring the native script host must install the script clock"
    );

    // Author and attach a `Ticker`, so the reads below come from a real script.
    PendingScriptFields::register(&mut app.world);
    let _ticker = author(&mut app, TICKER, &[]);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(FIRST);
    app.run_once();

    let time = app.world.resource::<Time>();
    assert_eq!(
        time.delta_time(),
        FIRST.as_secs_f32(),
        "the script clock must carry the engine frame delta, not zero"
    );
    assert_eq!(time.elapsed_time(), FIRST.as_secs_f64());
    assert_eq!(time.frame_count(), 1);
    assert_eq!(
        fixtures::update_count(),
        1,
        "the script must have ticked, or the read-back assertion below is vacuous"
    );
    assert_ne!(
        fixtures::last_delta_bits(),
        fixtures::MISSING_DELTA_BITS,
        "the script asked for Time and got nothing: the declared read must \
         reach the host's own accessor"
    );
    assert_eq!(
        f32::from_bits(fixtures::last_delta_bits()),
        FIRST.as_secs_f32(),
        "the script's own `cx.delta_time()` must see the driven clock"
    );
    drop(time);

    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(SECOND);
    app.update();

    let time = app.world.resource::<Time>();
    assert_eq!(time.delta_time(), SECOND.as_secs_f32());
    assert!(
        time.elapsed_time() > FIRST.as_secs_f64(),
        "elapsed must advance across frames"
    );
    assert_eq!(time.frame_count(), 2);
}

/// Authored `#[field]` values - scalars, references and lists alike - reach the
/// script instance the attach pass constructs.
///
/// Nothing here can pass unless the whole staging path works: the AVAL payload,
/// the derive-emitted deserializer that decodes it, and the defaults it overlays.
/// The authored empty `tags` array is load-bearing: `Trail::default()` puts one
/// entry there, so reading back an empty list proves an authored `[]` is a value
/// rather than an absent field.
#[test]
fn authored_fields_reach_a_script() {
    const TARGET: &str = "6f1d2e3c-4b5a-4c7d-8e9f-0a1b2c3d4e5f";

    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();
    let mut app = fixture_app();
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");
    PendingScriptFields::register(&mut app.world);

    let _ticker = author(
        &mut app,
        TICKER,
        &[
            ("speed".to_owned(), Value::Integer(3)),
            ("label".to_owned(), Value::String("tick".to_owned())),
            ("target".to_owned(), Value::String(TARGET.to_owned())),
        ],
    );
    let trail = author(
        &mut app,
        TRAIL,
        &[
            (
                "weights".to_owned(),
                Value::Array(vec![Value::Float(1.5), Value::Integer(-2)]),
            ),
            ("tags".to_owned(), Value::Array(Vec::new())),
            (
                "targets".to_owned(),
                Value::Array(vec![Value::String(TARGET.to_owned())]),
            ),
        ],
    );
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    app.run_once();
    assert_eq!(
        fixtures::ticker_summary(),
        format!("3|tick|{TARGET}|1"),
        "the script must see the authored scalars and reference it was staged"
    );
    assert_eq!(
        fixtures::trail_summary(),
        format!("[1.5, -2.0]|[]|{TARGET}"),
        "the script must see the authored lists it was staged, element for element"
    );

    // Despawn drops the instance through its own drop glue, freeing the lists.
    assert!(app.world.despawn(trail), "the entity should despawn");
}

// The registry-facing assertions - the metadata the linked-in records carry, the
// shared id-space claims wiring publishes, and the cross-language collision
// error - live in [`registry`]; the data-only install lives in [`data`]. The two
// behavioural passes live next door: the live physics-contact loop in
// [`events`], the guarded entry-point fault in [`faults`].

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn native_zone_declarations_install_zones_and_skip_engine_owners() {
    use acacia_core::{SettingBlend, SettingField, SettingSchema, SettingValue, SettingValueKind};
    use acacia_scripting_core::zone_schema_records::ZoneSchemaDeclaration;
    use acacia_zone::{ZoneOverrideRegistry, ZoneResolveMode};

    let encode = |name: &str| -> Vec<u8> {
        let schema = SettingSchema::new(
            name.into(),
            vec![
                SettingField::new(
                    "density".into(),
                    SettingValueKind::F32,
                    SettingValue::F32(0.5),
                    SettingBlend::Lerp,
                    "Density".into(),
                    String::new(),
                    None,
                    Vec::new(),
                    None,
                    None,
                    Vec::new(),
                )
                .unwrap(),
            ],
        )
        .unwrap();
        let value = acacia_binary::to_value(acacia_zone::__private::SchemaBody::new(
            &schema,
            ZoneResolveMode::Ordered,
        ))
        .unwrap();
        acacia_binary::binary_value::encode(&value).unwrap()
    };

    let mut app = App::new();
    super::wiring::register_zone_declarations(
        &mut app,
        vec![
            ZoneSchemaDeclaration {
                owner: "acacia-post".into(),
                schema: encode("acacia.post.Bloom"),
            },
            ZoneSchemaDeclaration {
                owner: "user-game-crate".into(),
                schema: encode("game.rs.Fog"),
            },
        ],
    )
    .expect("user zone schemas register cleanly");

    let registered: Vec<_> = acacia_zone::engine::zone_schemas(&app.world.resource::<ZoneOverrideRegistry>())
        .into_iter()
        .map(|(schema, _)| schema.type_name)
        .collect();
    assert_eq!(registered, ["game.rs.Fog"]);
}
