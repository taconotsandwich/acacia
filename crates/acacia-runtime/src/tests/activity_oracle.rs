//! Acceptance oracles for the activity policy: inactive entities cost no
//! per-frame work, and enabling an entity catches it up in one frame.
//!
//! Resources cannot be enumerated, so the resource side compares the typed
//! sinks in [`Sinks`]; the entity side covers every registered component.

use std::collections::BTreeSet;

use acacia_app::MinimalPlugins;
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{ChangeReader, World};
use acacia_node::{DefaultFn, DeserializeFn, NodeComponentRegistry, SerializeFn};

use super::*;

/// Component names whose per-frame writes on inactive entities are expected.
/// Reviewed like code: every entry needs a reason.
const SILENCE_ALLOWLIST: &[&str] = &[];

/// Component names whose values may differ after the round trip because they
/// hold frame counters or timestamps. Reviewed like code.
const ROUND_TRIP_ALLOWLIST: &[&str] = &[];

const ROUND_TRIP_FRAMES: usize = 3;

/// Every package of this build that has a component.
fn oracle_packages() -> Vec<&'static str> {
    let mut packages = vec![
        "acacia-core",
        "acacia-input",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-rendering3d",
        "acacia-ui",
        "acacia-audio",
        "acacia-physics2d",
        "acacia-physics3d",
    ];
    for (enabled, package) in [
        (cfg!(feature = "acacia-animation2d"), "acacia-animation2d"),
        (cfg!(feature = "acacia-animation3d"), "acacia-animation3d"),
        (cfg!(feature = "acacia-cameras"), "acacia-cameras"),
        (cfg!(feature = "acacia-cloth"), "acacia-cloth"),
        (cfg!(feature = "acacia-environment3d"), "acacia-environment3d"),
        (cfg!(feature = "acacia-lighting2d"), "acacia-lighting2d"),
        (cfg!(feature = "acacia-navigation2d"), "acacia-navigation2d"),
        (cfg!(feature = "acacia-navigation3d"), "acacia-navigation3d"),
        (cfg!(feature = "acacia-particles2d"), "acacia-particles2d"),
        (cfg!(feature = "acacia-particles3d"), "acacia-particles3d"),
        (cfg!(feature = "acacia-post"), "acacia-post"),
        (cfg!(feature = "acacia-terrain3d"), "acacia-terrain3d"),
        (cfg!(feature = "acacia-tilemap3d"), "acacia-tilemap3d"),
        (cfg!(feature = "acacia-tilemap"), "acacia-tilemap"),
        (cfg!(feature = "acacia-timeline"), "acacia-timeline"),
        (cfg!(feature = "acacia-tweening"), "acacia-tweening"),
        (cfg!(feature = "acacia-video"), "acacia-video"),
        (cfg!(feature = "acacia-water"), "acacia-water"),
    ] {
        if enabled {
            packages.push(package);
        }
    }
    packages
}

fn oracle_config() -> RuntimeConfig {
    let mut config = runtime_config_with_packages(&oracle_packages());
    // The adapter class comes from the test env, like the viewport tests.
    config.graphics.software_adapter =
        match acacia_gpu::adapter::gpu_adapter_policy().expect("valid GPU test adapter env") {
            acacia_core::SoftwareAdapterPolicy::Forbid => acacia_core::SoftwareAdapterPolicy::Forbid,
            acacia_core::SoftwareAdapterPolicy::Require => acacia_core::SoftwareAdapterPolicy::Require,
            // A player manifest names one adapter class; it has no "either".
            acacia_core::SoftwareAdapterPolicy::Allow => {
                panic!("the activity oracle needs ACACIA_GPU_TEST_ADAPTER=hardware or software")
            }
        };
    config
}

fn oracle_app() -> App {
    let config = oracle_config();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    crate::plugins::add_platform_plugins_for_config(&mut app, &config, crate::PlayerGraphics::default());
    if let Some(failure) = app.world.get_resource::<StartupError>() {
        panic!("oracle app failed to start: {}", failure.summary());
    }
    app
}

/// Per-frame outputs of the render, UI, audio and physics subsystems.
#[derive(Debug, PartialEq)]
struct Sinks {
    sprites: usize,
    instances: usize,
    ui_rects: usize,
    ui_texts: usize,
    ui_images: usize,
    virtual_voices: usize,
    bodies_2d: usize,
    colliders_2d: usize,
    joints_2d: usize,
    bodies_3d: usize,
    colliders_3d: usize,
    joints_3d: usize,
}

fn sinks(world: &World) -> Sinks {
    let ui = world.get_resource::<acacia_ui_paint::UIDrawList>();
    let audio = world.get_resource::<acacia_audio::Audio>();
    let physics_2d = world.get_resource::<acacia_physics2d::PhysicsWorld2D>();
    let physics_3d = world.get_resource::<acacia_physics3d::PhysicsWorld3D>();
    Sinks {
        sprites: acacia_render2d::collect_sprites(world).sprites.len(),
        instances: world
            .get_resource::<acacia_render3d::InstanceTable>()
            .map_or(0, |table| table.entity_count()),
        ui_rects: ui.as_ref().map_or(0, |list| list.rect_instances.len()),
        ui_texts: ui.as_ref().map_or(0, |list| list.text_instances.len()),
        ui_images: ui.as_ref().map_or(0, |list| list.image_instances.len()),
        virtual_voices: audio.as_ref().map_or(0, |audio| {
            acacia_audio::engine::AudioState::of(audio).voice_pool.virtual_count()
        }),
        bodies_2d: physics_2d.as_ref().map_or(0, |world| world.body_count()),
        colliders_2d: physics_2d.as_ref().map_or(0, |world| world.collider_count()),
        joints_2d: physics_2d.as_ref().map_or(0, |world| world.joint_count()),
        bodies_3d: physics_3d.as_ref().map_or(0, |world| world.body_count()),
        colliders_3d: physics_3d.as_ref().map_or(0, |world| world.collider_count()),
        joints_3d: physics_3d.as_ref().map_or(0, |world| world.joint_count()),
    }
}

/// One default-constructible component and the defaults of what it requires.
struct Recipe {
    name: &'static str,
    parts: Vec<(&'static str, DefaultFn, DeserializeFn)>,
}

fn recipes(world: &World) -> Vec<Recipe> {
    let registry = world.resource::<NodeComponentRegistry>();
    let mut names: Vec<&'static str> = registry
        .descriptors()
        .filter(|descriptor| descriptor.default_fn.is_some())
        .map(|descriptor| descriptor.name)
        .filter(|name| *name != "acacia.core.Disabled")
        .collect();
    names.sort_unstable();
    names
        .into_iter()
        .map(|name| {
            let mut ordered = Vec::new();
            collect_required(&registry, name, &mut ordered);
            let parts = ordered
                .into_iter()
                .filter_map(|part| {
                    let descriptor = registry.get_by_name(part)?;
                    Some((part, descriptor.default_fn.clone()?, descriptor.deserialize_fn.clone()))
                })
                .collect();
            Recipe { name, parts }
        })
        .collect()
}

/// Required components first, each once, then `name` itself.
fn collect_required(registry: &NodeComponentRegistry, name: &'static str, ordered: &mut Vec<&'static str>) {
    if ordered.contains(&name) {
        return;
    }
    for required in registry.requires(name) {
        collect_required(registry, required, ordered);
    }
    ordered.push(name);
}

/// Spawn one entity per recipe, optionally under `parent`.
fn spawn_recipes(
    world: &mut World,
    recipes: &[Recipe],
    parent: Option<Entity>,
    failures: &mut Vec<String>,
) -> Vec<(&'static str, Entity)> {
    let mut spawned = Vec::with_capacity(recipes.len());
    for recipe in recipes {
        let entity = world.spawn();
        if let Some(parent) = parent {
            world.set_parent(entity, parent);
        }
        for (part, default_fn, deserialize_fn) in &recipe.parts {
            let result = default_fn().and_then(|value| deserialize_fn(world, entity, &value));
            if let Err(error) = result {
                failures.push(format!("spawn {}: {part} failed: {error}", recipe.name));
            }
        }
        spawned.push((recipe.name, entity));
    }
    spawned
}

fn component_types(world: &World, entity: Entity) -> BTreeSet<(ComponentTypeId, &'static str)> {
    world
        .component_registry()
        .iter()
        .filter(|info| world.has_component_by_id(entity, info.type_id))
        .map(|info| (info.type_id, info.name))
        .collect()
}

/// Inactive entities, spawned self-disabled and under a disabled parent.
struct InactiveSet {
    entities: Vec<(&'static str, Entity)>,
}

fn spawn_inactive(world: &mut World, failures: &mut Vec<String>) -> InactiveSet {
    let recipes = recipes(world);
    let mut entities = spawn_recipes(world, &recipes, None, failures);
    for &(_, entity) in &entities {
        world.set_active(entity, false);
    }
    let root = world.spawn();
    world.set_active(root, false);
    entities.extend(spawn_recipes(world, &recipes, Some(root), failures));
    entities.push(("<disabled root>", root));
    InactiveSet { entities }
}

#[test]
#[ignore = "requires a GPU adapter and a baked player shader library"]
fn inactive_entities_cost_no_frame_work() {
    assert_no_frame_work(false);
}

#[test]
#[ignore = "requires a GPU adapter and a baked player shader library"]
fn disabled_components_cost_no_frame_work() {
    assert_no_frame_work(true);
}

fn set_components_enabled(world: &mut World, entity: Entity, enabled: bool) {
    for (type_id, _) in component_types(world, entity) {
        world.set_instance_enabled_by_id(entity, type_id, 0, enabled);
    }
}

fn assert_no_frame_work(components: bool) {
    let mut empty = oracle_app();
    empty.run_once();
    let empty_alive = empty.world.alive_count();
    empty.update();
    let empty_spawned = empty.world.alive_count() - empty_alive;
    let expected = sinks(&empty.world);

    let mut app = oracle_app();
    app.run_once();
    let mut failures = Vec::new();
    let inactive = if components {
        let entities = spawn_active(&mut app.world, &mut failures);
        for &(_, entity) in &entities {
            set_components_enabled(&mut app.world, entity, false);
            assert!(app.world.is_active_in_hierarchy(entity));
        }
        InactiveSet { entities }
    } else {
        spawn_inactive(&mut app.world, &mut failures)
    };
    let before: Vec<_> = inactive
        .entities
        .iter()
        .map(|&(_, entity)| component_types(&app.world, entity))
        .collect();
    let alive = app.world.alive_count();
    let reader = ChangeReader::from_cursor(app.world.change_cursor());
    app.update();
    let read = app.world.change_read(&reader);

    for (&(owner, entity), before) in inactive.entities.iter().zip(&before) {
        let after = component_types(&app.world, entity);
        for (_, name) in before.difference(&after) {
            if !SILENCE_ALLOWLIST.contains(name) {
                failures.push(format!("{owner}: removed {name}"));
            }
        }
        for &(type_id, name) in &after {
            if SILENCE_ALLOWLIST.contains(&name) {
                continue;
            }
            if !before.contains(&(type_id, name)) {
                failures.push(format!("{owner}: added {name}"));
                continue;
            }
            let change = app
                .world
                .component_change_by_id(entity, type_id, read)
                .expect("component present on a live entity");
            if change.changed {
                failures.push(format!("{owner}: wrote {name}"));
            }
        }
    }
    let spawned = app.world.alive_count() - alive;
    if spawned != empty_spawned {
        failures.push(format!(
            "frame spawned {spawned} entities, empty world spawned {empty_spawned}"
        ));
    }
    let actual = sinks(&app.world);
    if actual != expected {
        failures.push(format!("sinks {actual:?} != empty {expected:?}"));
    }

    let _ = empty.shutdown();
    let _ = app.shutdown();
    assert!(
        failures.is_empty(),
        "{} inactive-entity leaks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

fn serialized(
    world: &World,
    entity: Entity,
    serializers: &[(&'static str, SerializeFn)],
) -> Vec<(&'static str, Option<acacia_binary::Value>)> {
    serializers
        .iter()
        .filter(|(name, _)| !ROUND_TRIP_ALLOWLIST.contains(name))
        .map(|(name, serialize_fn)| (*name, serialize_fn(world, entity).ok().flatten()))
        .collect()
}

fn serializers(world: &World) -> Vec<(&'static str, SerializeFn)> {
    let registry = world.resource::<NodeComponentRegistry>();
    let mut serializers: Vec<_> = registry
        .descriptors()
        .filter_map(|descriptor| Some((descriptor.name, descriptor.serialize_fn.clone()?)))
        .collect();
    serializers.sort_unstable_by_key(|(name, _)| *name);
    serializers
}

fn spawn_active(world: &mut World, failures: &mut Vec<String>) -> Vec<(&'static str, Entity)> {
    let recipes = recipes(world);
    spawn_recipes(world, &recipes, None, failures)
}

#[test]
#[ignore = "requires a GPU adapter and a baked player shader library"]
fn enabling_catches_up_in_one_frame() {
    assert_enabling_catches_up(false);
}

#[test]
#[ignore = "requires a GPU adapter and a baked player shader library"]
fn enabling_components_catches_up_in_one_frame() {
    assert_enabling_catches_up(true);
}

fn assert_enabling_catches_up(components: bool) {
    let mut failures = Vec::new();

    let mut reference = oracle_app();
    reference.run_once();
    let reference_entities = spawn_active(&mut reference.world, &mut failures);
    reference.update();

    let mut app = oracle_app();
    app.run_once();
    let entities = spawn_active(&mut app.world, &mut failures);
    for &(_, entity) in &entities {
        if components {
            set_components_enabled(&mut app.world, entity, false);
        } else {
            app.world.set_active(entity, false);
        }
    }
    for _ in 0..ROUND_TRIP_FRAMES {
        app.update();
    }
    for &(_, entity) in &entities {
        if components {
            set_components_enabled(&mut app.world, entity, true);
        } else {
            app.world.set_active(entity, true);
        }
    }
    app.update();

    let serializers = serializers(&app.world);
    for (&(owner, entity), &(_, reference_entity)) in entities.iter().zip(&reference_entities) {
        let actual = serialized(&app.world, entity, &serializers);
        let expected = serialized(&reference.world, reference_entity, &serializers);
        for ((name, actual), (_, expected)) in actual.iter().zip(&expected) {
            if actual != expected {
                failures.push(format!("{owner}: {name} {actual:?} != {expected:?}"));
            }
        }
    }
    let actual = sinks(&app.world);
    let expected = sinks(&reference.world);
    if actual != expected {
        failures.push(format!("sinks {actual:?} != reference {expected:?}"));
    }

    let _ = reference.shutdown();
    let _ = app.shutdown();
    assert!(
        failures.is_empty(),
        "{} round-trip differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
#[ignore = "requires a GPU adapter and a baked player shader library"]
fn despawn_leaves_no_frame_work() {
    let mut empty = oracle_app();
    empty.run_once();
    empty.update();
    empty.update();
    let expected = sinks(&empty.world);
    let expected_alive = empty.world.alive_count();

    let mut app = oracle_app();
    app.run_once();
    let mut failures = Vec::new();
    let entities = spawn_active(&mut app.world, &mut failures);
    app.update();
    for &(_, entity) in &entities {
        app.world.despawn(entity);
    }
    app.update();

    let actual = sinks(&app.world);
    if actual != expected {
        failures.push(format!("sinks {actual:?} != empty {expected:?}"));
    }
    let alive = app.world.alive_count();
    if alive != expected_alive {
        failures.push(format!("{alive} entities alive, empty world has {expected_alive}"));
    }

    let _ = empty.shutdown();
    let _ = app.shutdown();
    assert!(
        failures.is_empty(),
        "{} despawn leftovers:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// A world of a rendering client holds cameras, sprites, meshes, lights and UI,
/// and its scripts read them, whether or not anything is drawn.
#[test]
fn every_component_runs_in_a_headless_player_without_a_graphics_device() {
    let mut flat = runtime_2d_config();
    let mut full = runtime_config_with_packages(&oracle_packages());
    assert!(flat.is_2d_only() && !full.is_2d_only());
    for config in [&mut flat, &mut full] {
        config.output = PlayerOutput::Headless;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        crate::plugins::add_platform_plugins_for_config(&mut app, config, crate::PlayerGraphics::default());
        if let Some(failure) = app.world.get_resource::<StartupError>() {
            panic!("headless player failed to start: {}", failure.summary());
        }
        app.run_once();
        let mut failures = Vec::new();
        let entities = spawn_active(&mut app.world, &mut failures);
        for _ in 0..ROUND_TRIP_FRAMES {
            app.update();
        }
        assert_eq!(failures, [""; 0]);
        for (name, entity) in entities {
            assert!(app.world.is_alive(entity), "{name} is gone");
        }
        assert!(app.world.get_resource::<acacia_gpu::GpuDevice>().is_none());
        app.shutdown().expect("headless player shutdown");
    }
}
