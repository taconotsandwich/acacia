//! `bind_material_overrides`: held writes are judged once the material's
//! layout is published, a set whose material changed is cleared, and a set
//! left with no renderer goes.

use acacia_core::{AssetId, Entity, MaterialPipelineKind};
use acacia_ecs::World;

use super::*;
use crate::engine::{MaterialOverrideIndex, check_set_uniform};

fn world() -> World {
    let mut world = World::new();
    install(&mut world);
    world
}

fn spawn_mesh(world: &mut World, material: MaterialId) -> Entity {
    let entity = world.spawn();
    world.insert(entity, MeshRenderer::default().with_material(material));
    entity
}

fn write(world: &mut World, entity: Entity, name: &str, kind: MaterialPropertyKind, value: [u32; 4]) {
    let overrides = world.get_component_mut::<MaterialOverrides>(entity).unwrap();
    let write = check_set_uniform(overrides, pending(), key(name), kind, value).unwrap();
    apply_set(overrides, write);
}

fn state(world: &mut World, entity: Entity) -> MaterialOverridesState {
    MaterialOverridesState::of(&world.read_component::<MaterialOverrides>(entity).unwrap().clone()).clone()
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
        let state = state(&mut world, entity);
        assert!(state.entries().is_empty());
        assert_eq!(state.binding_signature(), None);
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
    let held = state(&mut world, entity);
    assert_eq!((held.binding_signature(), held.entries().len()), (None, 3));
    assert_eq!(indexed(&world), [entity]);

    publish(&mut world, material);
    bind_material_overrides(&mut world);
    let judged = state(&mut world, entity);
    assert_eq!(judged.binding_signature(), Some(project_layout().signature()));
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
    let state = state(&mut world, entity);
    assert!(state.entries().is_empty());
    assert_eq!(state.binding_signature(), Some(project_layout().signature()));
    assert!(indexed(&world).is_empty());
}

#[test]
fn changing_the_material_clears_a_set_bound_to_another_layout() {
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
        .set_material(same_shader);
    bind_material_overrides(&mut world);
    assert_eq!(state(&mut world, entity).entries().len(), 1);
    assert_eq!(indexed(&world), [entity]);

    world
        .get_component_mut::<MeshRenderer>(entity)
        .unwrap()
        .set_material(builtin);
    bind_material_overrides(&mut world);
    let cleared = state(&mut world, entity);
    assert!(cleared.entries().is_empty());
    assert_eq!(cleared.binding_signature(), None);
    assert!(indexed(&world).is_empty());
}

#[test]
fn an_unloaded_material_keeps_a_bound_set_as_it_is() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, material);
    publish(&mut world, material);
    write(&mut world, entity, "glow", MaterialPropertyKind::Float, words(&[0.5]));
    bind_material_overrides(&mut world);
    world.resource_mut::<MaterialBindingLayouts>().retain(|_| false);
    bind_material_overrides(&mut world);
    let kept = state(&mut world, entity);
    assert_eq!(kept.entries().len(), 1);
    assert_eq!(kept.binding_signature(), Some(project_layout().signature()));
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

#[test]
fn a_node_with_two_renderers_keeps_its_held_writes() {
    let mut world = world();
    let material = MaterialId(AssetId::new());
    let entity = spawn_mesh(&mut world, material);
    world.insert(entity, Decal::default().with_material(material.0));
    publish(&mut world, material);
    write(
        &mut world,
        entity,
        "missing",
        MaterialPropertyKind::Float,
        words(&[0.5]),
    );
    bind_material_overrides(&mut world);
    let held = state(&mut world, entity);
    assert_eq!((held.binding_signature(), held.entries().len()), (None, 1));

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
