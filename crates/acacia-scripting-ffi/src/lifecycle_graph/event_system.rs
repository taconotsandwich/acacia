use std::any::TypeId;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_ecs::query::access::Access;
use acacia_ecs::system::function_system::System;
use acacia_ecs::world::World;
use acacia_ecs::world_access::WorldAccess;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_control_dispatch::ManagedControlPacket;
use acacia_scripting_core::managed_lifecycle::ManagedLifecycleDescriptor;

use super::event_frame::{ManagedLifecycleEventFrame, ManagedLifecycleEventNode};

pub(crate) struct ManagedDeclaredEventSystem {
    name: String,
    node: ManagedLifecycleEventNode,
    access: Access,
    packet: ManagedControlPacket,
}

impl ManagedDeclaredEventSystem {
    pub(crate) fn new(node: ManagedLifecycleEventNode, descriptor: &ManagedLifecycleDescriptor) -> Self {
        let mut access = Access::new();
        access.add_resource_read(TypeId::of::<ManagedLifecycleEventFrame>());
        for key in descriptor.reads() {
            access.add_logical_read(*key);
        }
        for key in descriptor.writes() {
            access.add_logical_write(*key);
        }
        Self {
            name: format!(
                "managed::event::{:?}::{:#018x}",
                node.control,
                node.script_type_id.value()
            ),
            node,
            access,
            packet: ManagedControlPacket::default(),
        }
    }
}

impl System for ManagedDeclaredEventSystem {
    fn name(&self) -> &str {
        &self.name
    }

    fn access(&self) -> &Access {
        &self.access
    }

    fn run_shared(&mut self, world: WorldAccess<'_>) {
        let frame = world
            .get_resource::<ManagedLifecycleEventFrame>()
            .expect("managed lifecycle event frame resource");
        if frame.is_cancelled() {
            return;
        }
        let Some(entries) = frame.entries(self.node) else {
            return;
        };
        let result = catch_unwind(AssertUnwindSafe(|| {
            world_ptr::with_world_access_blocked(|| {
                let mut dispatch = || {
                    self.packet
                        .dispatch(frame.callback(), frame.storage_epoch(), self.node.control, entries)
                };
                match frame.clock() {
                    Some(clock) => clock.run(dispatch),
                    None => dispatch(),
                }
            })
            .expect("declared lifecycle event could not block direct world access")
        }));
        match result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                frame.cancel();
                panic!("{error}");
            }
            Err(payload) => {
                frame.cancel();
                resume_unwind(payload);
            }
        }
    }

    fn initialize(&mut self, _world: &mut World) {}
}
