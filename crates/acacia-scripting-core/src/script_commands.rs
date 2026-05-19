use std::cell::{Cell, RefCell};

use crate::types::FfiTransform;
use acacia_core::{ComponentTypeId, Entity};

/// A deferred command recorded during script dispatch (core ECS operations only).
#[derive(Debug)]
pub enum CoreCommand {
    Despawn(Entity),
    SetParent {
        child: Entity,
        parent: Entity,
    },
    RemoveParent(Entity),
    InsertComponentById {
        entity: Entity,
        component_id: ComponentTypeId,
        data: Vec<u8>,
    },
    RemoveComponentById {
        entity: Entity,
        component_id: ComponentTypeId,
    },
    SetActive {
        entity: Entity,
        active: bool,
    },
    SetTransform {
        entity: Entity,
        transform: FfiTransform,
    },
    SetPosition {
        entity: Entity,
        position: [f32; 3],
    },
    SetName {
        entity: Entity,
        name: String,
    },
    AddInstanceById {
        entity: Entity,
        component_id: ComponentTypeId,
        data: Vec<u8>,
    },
    RemoveInstanceById {
        entity: Entity,
        component_id: ComponentTypeId,
        extra_index: usize,
    },
}

thread_local! {
    static DEFERRED: Cell<bool> = const { Cell::new(false) };
    static COMMANDS: RefCell<Vec<CoreCommand>> = const { RefCell::new(Vec::new()) };
}

/// Returns `true` if structural FFI calls should be deferred.
pub fn is_deferred() -> bool {
    DEFERRED.with(|d| d.get())
}

/// Enable deferred mode.
pub fn enter_deferred() {
    DEFERRED.with(|d| d.set(true));
}

/// Disable deferred mode.
pub fn exit_deferred() {
    DEFERRED.with(|d| d.set(false));
}

/// Push a core command into the buffer.
pub fn push_command(cmd: CoreCommand) {
    COMMANDS.with(|c| c.borrow_mut().push(cmd));
}

/// Take all buffered core commands, leaving the buffer empty.
pub fn take_commands() -> Vec<CoreCommand> {
    COMMANDS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Apply a vector of core commands to the world.
pub fn apply_core_commands(world: &mut acacia_ecs::World, commands: Vec<CoreCommand>) {
    for cmd in commands {
        match cmd {
            CoreCommand::Despawn(entity) => {
                world.despawn(entity);
            }
            CoreCommand::SetParent { child, parent } => {
                if world.is_alive(child) && world.is_alive(parent) {
                    world.set_parent(child, parent);
                }
            }
            CoreCommand::RemoveParent(child) => {
                if world.is_alive(child) {
                    world.remove_parent(child);
                }
            }
            CoreCommand::InsertComponentById {
                entity,
                component_id,
                data,
            } => {
                if world.is_alive(entity) {
                    unsafe {
                        let _ = world.add_component_by_id(
                            entity,
                            component_id,
                            data.as_ptr(),
                            data.len(),
                        );
                    }
                }
            }
            CoreCommand::RemoveComponentById {
                entity,
                component_id,
            } => {
                if world.is_alive(entity) {
                    let _ = world.remove_component_by_id(entity, component_id);
                }
            }
            CoreCommand::SetActive { entity, active } => {
                if world.is_alive(entity) {
                    world.set_active(entity, active);
                }
            }
            CoreCommand::SetTransform { entity, transform } => {
                if world.is_alive(entity) {
                    let lt: acacia_ecs::transform::LocalTransform = transform.into();
                    world.add_component(entity, lt);
                }
            }
            CoreCommand::SetPosition { entity, position } => {
                if world.is_alive(entity) {
                    if let Some(lt) =
                        world.get_component_mut::<acacia_ecs::transform::LocalTransform>(entity)
                    {
                        lt.position = glam::Vec3::new(position[0], position[1], position[2]);
                    }
                }
            }
            CoreCommand::SetName { entity, name } => {
                if world.is_alive(entity) {
                    world.add_component(entity, acacia_ecs::tags::Name(name));
                }
            }
            CoreCommand::AddInstanceById {
                entity,
                component_id,
                data,
            } => {
                if world.is_alive(entity) {
                    unsafe {
                        let _ = world.add_instance_by_id(
                            entity,
                            component_id,
                            data.as_ptr(),
                            data.len(),
                        );
                    }
                }
            }
            CoreCommand::RemoveInstanceById {
                entity,
                component_id,
                extra_index,
            } => {
                if world.is_alive(entity) {
                    world.remove_instance_by_id(entity, component_id, extra_index);
                }
            }
        }
    }
}

/// Flush all buffered core commands.
pub fn flush_core_commands(world: &mut acacia_ecs::World) {
    let commands = take_commands();
    apply_core_commands(world, commands);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::transform::LocalTransform;
    use acacia_ecs::World;

    fn setup() -> World {
        exit_deferred();
        let _ = take_commands();
        let mut world = World::new();
        world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
        world.register_component::<acacia_ecs::hierarchy::Children>("Children");
        world.register_component::<acacia_ecs::disable::Disabled>("Disabled");
        world.register_component::<acacia_ecs::disable::DisabledByParent>("DisabledByParent");
        world
    }

    #[test]
    fn deferred_mode_default_off() {
        exit_deferred();
        assert!(!is_deferred());
    }

    #[test]
    fn enter_exit_deferred() {
        exit_deferred();
        enter_deferred();
        assert!(is_deferred());
        exit_deferred();
        assert!(!is_deferred());
    }

    #[test]
    fn push_and_take_commands() {
        let _ = take_commands();
        let entity = Entity::new(0, 1);
        push_command(CoreCommand::Despawn(entity));
        push_command(CoreCommand::SetActive {
            entity,
            active: false,
        });
        let cmds = take_commands();
        assert_eq!(cmds.len(), 2);
        assert!(take_commands().is_empty());
    }

    #[test]
    fn flush_despawn_defers_until_flush() {
        let mut world = setup();
        let entity = world.spawn();
        assert!(world.is_alive(entity));

        push_command(CoreCommand::Despawn(entity));
        assert!(
            world.is_alive(entity),
            "entity must still be alive before flush"
        );

        flush_core_commands(&mut world);
        assert!(!world.is_alive(entity), "entity must be dead after flush");
    }

    #[test]
    fn flush_set_parent() {
        let mut world = setup();
        let parent = world.spawn();
        let child = world.spawn();

        push_command(CoreCommand::SetParent { child, parent });
        flush_core_commands(&mut world);

        let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
        assert!(p.is_some());
        assert_eq!(p.unwrap().0, parent);
    }

    #[test]
    fn flush_remove_parent() {
        let mut world = setup();
        let parent = world.spawn();
        let child = world.spawn();
        world.set_parent(child, parent);

        push_command(CoreCommand::RemoveParent(child));
        flush_core_commands(&mut world);

        let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
        assert!(p.is_none());
    }

    #[test]
    fn flush_set_active() {
        let mut world = setup();
        let entity = world.spawn();

        push_command(CoreCommand::SetActive {
            entity,
            active: false,
        });
        flush_core_commands(&mut world);

        let disabled = world
            .get_component::<acacia_ecs::disable::Disabled>(entity)
            .is_some();
        assert!(disabled, "entity must be disabled after flush");
    }

    #[test]
    fn flush_skips_dead_entities() {
        let mut world = setup();
        let entity = world.spawn();
        world.despawn(entity);

        push_command(CoreCommand::SetActive {
            entity,
            active: false,
        });
        flush_core_commands(&mut world);
    }

    #[test]
    fn flush_preserves_command_order() {
        let mut world = setup();
        let parent = world.spawn();
        let child = world.spawn();

        push_command(CoreCommand::SetParent { child, parent });
        push_command(CoreCommand::Despawn(parent));

        flush_core_commands(&mut world);

        assert!(!world.is_alive(parent));
        let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
        assert!(p.is_some(), "set_parent must have run before despawn");
    }

    #[test]
    fn flush_insert_component_by_id() {
        let mut world = setup();
        let entity = world.spawn();

        let comp_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            comp_id,
            std::alloc::Layout::new::<[u8; 4]>(),
            None,
            None,
            "TestComp",
        );

        let data = vec![1u8, 2, 3, 4];
        push_command(CoreCommand::InsertComponentById {
            entity,
            component_id: comp_id,
            data,
        });

        assert!(
            !world.has_component_by_id(entity, comp_id),
            "component must not exist before flush"
        );

        flush_core_commands(&mut world);

        assert!(
            world.has_component_by_id(entity, comp_id),
            "component must exist after flush"
        );
    }

    #[test]
    fn flush_remove_component_by_id() {
        let mut world = setup();
        let entity = world.spawn();

        let comp_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            comp_id,
            std::alloc::Layout::new::<[u8; 4]>(),
            None,
            None,
            "TestComp",
        );
        let data = [0u8; 4];
        unsafe {
            let _ = world.add_component_by_id(entity, comp_id, data.as_ptr(), 4);
        }

        push_command(CoreCommand::RemoveComponentById {
            entity,
            component_id: comp_id,
        });

        flush_core_commands(&mut world);

        assert!(
            !world.has_component_by_id(entity, comp_id),
            "component must be removed after flush"
        );
    }

    #[test]
    fn flush_set_transform() {
        let mut world = setup();
        world.register_component::<LocalTransform>("LocalTransform");
        let entity = world.spawn();

        let transform = FfiTransform {
            position: crate::types::FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: crate::types::FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: crate::types::FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        push_command(CoreCommand::SetTransform { entity, transform });
        flush_core_commands(&mut world);

        let lt = world.get_component::<LocalTransform>(entity);
        assert!(lt.is_some(), "LocalTransform must exist after flush");
        let lt = lt.unwrap();
        assert_eq!(lt.position, glam::Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn flush_set_position() {
        let mut world = setup();
        world.register_component::<LocalTransform>("LocalTransform");
        let entity = world.spawn();

        let original = LocalTransform {
            position: glam::Vec3::ZERO,
            rotation: glam::Quat::from_rotation_y(1.0),
            scale: glam::Vec3::new(2.0, 2.0, 2.0),
        };
        world.add_component(entity, original);

        push_command(CoreCommand::SetPosition {
            entity,
            position: [5.0, 6.0, 7.0],
        });
        flush_core_commands(&mut world);

        let lt = world.get_component::<LocalTransform>(entity).unwrap();
        assert_eq!(lt.position, glam::Vec3::new(5.0, 6.0, 7.0));
        assert_eq!(
            lt.scale,
            glam::Vec3::new(2.0, 2.0, 2.0),
            "scale must be unchanged"
        );
    }

    #[test]
    fn flush_set_name() {
        let mut world = setup();
        world.register_component::<acacia_ecs::tags::Name>("Name");
        let entity = world.spawn();

        push_command(CoreCommand::SetName {
            entity,
            name: "Player".to_string(),
        });
        flush_core_commands(&mut world);

        let name = world.get_component::<acacia_ecs::tags::Name>(entity);
        assert!(name.is_some(), "Name must exist after flush");
        assert_eq!(name.unwrap().0, "Player");
    }
}
