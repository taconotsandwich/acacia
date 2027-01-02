//! `bind_material_overrides`: held writes are judged once the material's
//! layout is published, whatever the set held before, the entries of a
//! material the renderer drew before go, and a set left with no renderer
//! goes. A frame that changes no set marks nothing.

use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, Entity, MaterialPipelineKind};
use acacia_ecs::{IntoSystem, Res, ResMut, Resource, System, World};

use super::*;
use crate::engine::{MaterialOverrideIndex, check_set_uniform};

fn world() -> World {
    let mut world = World::new();
    install(&mut world);
    world
}

fn spawn_mesh(world: &mut World, material: MaterialId) -> Entity {
    let entity = world.spawn();
    world.insert(entity, MeshRenderer::default().with_material(material.into()));
    entity
}

fn write(world: &mut World, entity: Entity, name: &str, kind: MaterialPropertyKind, value: [u32; 4]) {
    let mut overrides = world.get_component_mut::<MaterialOverrides>(entity).unwrap();
    let write = check_set_uniform(&overrides, pending(), key(name), kind, value).unwrap();
    apply_set(&mut overrides, write);
}

fn state(world: &mut World, entity: Entity) -> MaterialOverridesState {
    MaterialOverridesState::of(&world.read_component::<MaterialOverrides>(entity).unwrap().clone()).clone()
}

/// The layout signature each entry of `entity` was checked against.
fn signatures(world: &mut World, entity: Entity) -> Vec<Option<u64>> {
    let state = state(world, entity);
    state.entries().iter().map(|entry| entry.signature()).collect()
}

fn indexed(world: &World) -> Vec<Entity> {
    world.resource::<MaterialOverrideIndex>().entities().to_vec()
}

fn publish(world: &mut World, material: MaterialId) {
    let layout = project_layout();
    world
        .resource_mut::<MaterialBindingLayouts>()
        .publish(material, layout, |_, _| [0; 4]);
}

#[test]
fn every_renderer_carries_a_set_from_the_start() {
    let mut world = world();
    let mesh = spawn_mesh(&mut world, MaterialId(AssetId::new()));
    let billboard = world.spawn();
    world.insert(billboard, BillboardRenderer::default());
    let decal = world.spawn();
    world.insert(decal, Decal::default());
    for entity in [mesh, billboard, decal] {
        assert!(state(&mut world, entity).entries().is_empty());
    }
    install_material_overrides(&mut world);
    assert!(world.get_resource::<MaterialBindingLayouts>().is_some());
}

#[test]
fn writes_wait_for_the_layout_and_are_judged_when_it_is_published() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, material);
    write(&mut world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    write(&mut world, entity, "tint", MaterialPropertyKind::Vec4, words(&[1.0; 4]));
    write(
        &mut world,
        entity,
        "missing",
        MaterialPropertyKind::Float,
        words(&[1.0]),
    );

    bind_material_overrides(&mut world);
    assert_eq!(signatures(&mut world, entity), [None; 3]);
    assert_eq!(indexed(&world), [entity]);

    publish(&mut world, material);
    bind_material_overrides(&mut world);
    let judged = state(&mut world, entity);
    assert_eq!(signatures(&mut world, entity), [Some(project_layout().signature())]);
    assert_eq!(
        judged.entries().iter().map(|entry| entry.key()).collect::<Vec<_>>(),
        [key("glow")]
    );
    assert_eq!(judged.drawn_entries(project_layout().signature()).len(), 1);
    assert!(judged.drawn_entries(0).is_empty());
    assert_eq!(indexed(&world), [entity]);
}

#[test]
fn a_set_whose_only_writes_are_dropped_leaves_the_index() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, material);
    publish(&mut world, material);
    write(
        &mut world,
        entity,
        "glow",
        MaterialPropertyKind::Color,
        words(&[1.0; 4]),
    );
    bind_material_overrides(&mut world);
    assert!(state(&mut world, entity).entries().is_empty());
    assert!(indexed(&world).is_empty());
}

#[test]
fn changing_the_material_clears_the_entries_of_another_layout() {
    let mut world = world();
    let first = MaterialId(AssetId::new());
    let same_shader = MaterialId(AssetId::new());
    let builtin = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, first);
    publish(&mut world, first);
    publish(&mut world, same_shader);
    world
        .resource_mut::<MaterialBindingLayouts>()
        .publish_builtin(builtin, MaterialPipelineKind::Pbr, |_, _| [0; 4]);
    write(&mut world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    bind_material_overrides(&mut world);

    world
        .get_component_mut::<MeshRenderer>(entity)
        .unwrap()
        .set_material(same_shader.into());
    bind_material_overrides(&mut world);
    assert_eq!(state(&mut world, entity).entries().len(), 1);
    assert_eq!(indexed(&world), [entity]);

    world
        .get_component_mut::<MeshRenderer>(entity)
        .unwrap()
        .set_material(builtin.into());
    bind_material_overrides(&mut world);
    assert!(state(&mut world, entity).entries().is_empty());
    assert!(indexed(&world).is_empty());
}

/// A renderer of a loaded project material with `glow` bound to its layout.
fn spawn_bound(world: &mut World) -> Entity {
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(world, material);
    publish(world, material);
    write(world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    bind_material_overrides(world);
    entity
}

/// Point `entity` at a material that has not loaded.
fn draw_unloaded(world: &mut World, entity: Entity) -> MaterialId {
    let material = MaterialId(AssetId::new());
    world
        .get_component_mut::<MeshRenderer>(entity)
        .unwrap()
        .set_material(material.into());
    material
}

/// Load `material` as a built-in lit material, bind, and return the keys
/// `entity` then draws, which are all it holds.
fn drawn_as_lit(world: &mut World, entity: Entity, material: MaterialId) -> Vec<MaterialPropertyKey> {
    let mut layouts = world.resource_mut::<MaterialBindingLayouts>();
    layouts.publish_builtin(material, MaterialPipelineKind::Lit, |_, _| [0; 4]);
    let signature = layouts.builtin_layout(MaterialPipelineKind::Lit).signature();
    bind_material_overrides(world);
    let state = state(world, entity);
    let drawn = state.drawn_entries(signature);
    assert_eq!(drawn, state.entries());
    drawn.iter().map(|entry| entry.key()).collect()
}

#[test]
fn a_write_held_in_an_emptied_set_outlives_the_layout_the_set_was_bound_to() {
    let mut world = world();
    let entity = spawn_bound(&mut world);
    apply_clear(
        &mut world.get_component_mut::<MaterialOverrides>(entity).unwrap(),
        key("glow"),
    );
    let material = draw_unloaded(&mut world, entity);
    write(
        &mut world,
        entity,
        "shininess",
        MaterialPropertyKind::Float,
        words(&[8.0]),
    );
    bind_material_overrides(&mut world);
    assert_eq!(
        drawn_as_lit(&mut world, entity, material),
        [lit_material_keys::SHININESS]
    );
    assert_eq!(indexed(&world), [entity]);
}

#[test]
fn entries_of_another_layout_go_and_held_writes_stay() {
    let mut world = world();
    let entity = spawn_bound(&mut world);
    let material = draw_unloaded(&mut world, entity);
    write(
        &mut world,
        entity,
        "shininess",
        MaterialPropertyKind::Float,
        words(&[8.0]),
    );
    bind_material_overrides(&mut world);
    assert_eq!(state(&mut world, entity).entries().len(), 2);
    assert_eq!(
        drawn_as_lit(&mut world, entity, material),
        [lit_material_keys::SHININESS]
    );
}

#[test]
fn a_held_write_is_judged_under_the_layout_the_set_is_bound_to() {
    let mut world = world();
    let entity = spawn_bound(&mut world);
    let same_shader = draw_unloaded(&mut world, entity);
    write(&mut world, entity, "tint", MaterialPropertyKind::Vec4, words(&[1.0; 4]));
    write(
        &mut world,
        entity,
        "missing",
        MaterialPropertyKind::Float,
        words(&[1.0]),
    );
    publish(&mut world, same_shader);
    let signature = project_layout().signature();
    assert!(state(&mut world, entity).drawn_entries(signature).is_empty());

    bind_material_overrides(&mut world);
    let kept = state(&mut world, entity);
    assert_eq!(
        kept.entries().iter().map(|entry| entry.key()).collect::<Vec<_>>(),
        [key("glow")]
    );
    assert_eq!(kept.drawn_entries(signature), kept.entries());
}

#[test]
fn a_held_write_over_a_bound_entry_is_judged_in_its_place() {
    let mut world = world();
    let entity = spawn_bound(&mut world);
    let same_shader = draw_unloaded(&mut world, entity);
    write(&mut world, entity, "glow", MaterialPropertyKind::Vec4, words(&[1.0; 4]));
    publish(&mut world, same_shader);
    bind_material_overrides(&mut world);
    assert!(state(&mut world, entity).entries().is_empty());
    assert!(indexed(&world).is_empty());
}

#[test]
fn an_instantiated_copy_carries_the_overrides_and_changes_alone() {
    let mut world = world();
    let source = spawn_bound(&mut world);
    let reserved = world.reserve_entity();
    let copies = [
        world.clone_entity_recursive(source, None).unwrap(),
        world.clone_entity_recursive_into(source, reserved).unwrap(),
    ];
    bind_material_overrides(&mut world);
    let mut expected = vec![source, copies[0], copies[1]];
    expected.sort_unstable_by_key(|entity| entity.index());
    assert_eq!(indexed(&world), expected);
    let signature = project_layout().signature();
    let drawn = |world: &mut World, entity| state(world, entity).drawn_entries(signature).to_vec();
    let original = drawn(&mut world, source);
    assert_eq!(original.len(), 1);
    for copy in copies {
        assert_eq!(drawn(&mut world, copy), original);
    }

    write(
        &mut world,
        copies[0],
        "glow",
        MaterialPropertyKind::Float,
        words(&[0.75]),
    );
    apply_clear_all(&mut world.get_component_mut::<MaterialOverrides>(copies[1]).unwrap());
    bind_material_overrides(&mut world);
    let changed = drawn(&mut world, copies[0]);
    assert_eq!(
        changed.iter().map(|entry| entry.value()).collect::<Vec<_>>(),
        [MaterialOverrideValue::Uniform {
            kind: MaterialPropertyKind::Float,
            words: words(&[0.75]),
        }]
    );
    assert!(drawn(&mut world, copies[1]).is_empty());
    assert_eq!(drawn(&mut world, source), original);
}

#[test]
fn an_unloaded_material_keeps_a_judged_set_as_it_is() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, material);
    publish(&mut world, material);
    write(&mut world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    bind_material_overrides(&mut world);
    world.resource_mut::<MaterialBindingLayouts>().retain(|_| false);
    bind_material_overrides(&mut world);
    assert_eq!(signatures(&mut world, entity), [Some(project_layout().signature())]);
}

#[test]
fn losing_the_last_renderer_drops_the_set() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, material);
    write(&mut world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    bind_material_overrides(&mut world);
    assert_eq!(indexed(&world), [entity]);

    assert!(world.remove_component::<MeshRenderer>(entity));
    bind_material_overrides(&mut world);
    assert!(world.read_component::<MaterialOverrides>(entity).is_none());
    assert!(indexed(&world).is_empty());
}

/// Whether a system that runs after each bind saw the index and the layouts
/// changed.
#[derive(Default)]
struct Seen(Vec<(bool, bool)>);

impl Resource for Seen {}

fn look(index: Res<'_, MaterialOverrideIndex>, layouts: Res<'_, MaterialBindingLayouts>, mut seen: ResMut<'_, Seen>) {
    seen.0.push((index.is_changed(), layouts.is_changed()));
}

#[test]
fn a_frame_that_changes_no_set_marks_neither_the_index_nor_the_layouts() {
    let mut world = world();
    world.insert_resource(Seen::default());
    let mut look = look.into_system();
    look.initialize(&mut world);
    let mut frame = |world: &mut World| {
        bind_material_overrides(world);
        look.run(world);
        *world.resource::<Seen>().0.last().unwrap()
    };
    let loaded = MaterialId(AssetId::new());
    let loading = MaterialId(AssetId::new());
    publish(&mut world, loaded);
    let bound = spawn_mesh(&mut world, loaded);
    let held = spawn_mesh(&mut world, loading);
    let empty = spawn_mesh(&mut world, loaded);
    for entity in [bound, held] {
        write(&mut world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    }
    assert_eq!(frame(&mut world), (true, true));
    assert_eq!(indexed(&world), [bound, held]);
    for _ in 0..2 {
        assert_eq!(frame(&mut world), (false, false));
    }

    // The bind judges the held write and has nothing left for the frame after.
    publish(&mut world, loading);
    assert_eq!(frame(&mut world), (true, true));
    assert_eq!(signatures(&mut world, held), [Some(project_layout().signature())]);
    assert_eq!(frame(&mut world), (false, false));

    write(&mut world, empty, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    assert_eq!(frame(&mut world), (true, false));
    assert_eq!(indexed(&world), [bound, held, empty]);
    assert_eq!(frame(&mut world), (false, false));

    world.despawn(held);
    assert_eq!(frame(&mut world), (true, false));
    assert_eq!(indexed(&world), [bound, empty]);
    assert_eq!(frame(&mut world), (false, false));
}

#[test]
fn a_node_with_two_renderers_keeps_its_held_writes() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, material);
    world.insert(entity, Decal::default().with_material(material.into()));
    publish(&mut world, material);
    write(
        &mut world,
        entity,
        "missing",
        MaterialPropertyKind::Float,
        words(&[0.5]),
    );
    bind_material_overrides(&mut world);
    assert_eq!(signatures(&mut world, entity), [None]);

    assert!(world.remove_component::<Decal>(entity));
    bind_material_overrides(&mut world);
    assert!(state(&mut world, entity).entries().is_empty());
}

#[test]
fn a_dead_entity_leaves_the_index() {
    let mut world = world();
    let entity = spawn_mesh(&mut world, MaterialId(AssetId::new()));
    write(&mut world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    bind_material_overrides(&mut world);
    world.despawn(entity);
    bind_material_overrides(&mut world);
    assert!(indexed(&world).is_empty());
}
