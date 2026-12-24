use std::any::TypeId;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_ecs::query::access::Access;
use acacia_ecs::system::function_system::System;
use acacia_ecs::world::World;
use acacia_ecs::world_access::WorldAccess;
use acacia_script_time::time::with_script_time_snapshot;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_lifecycle::ManagedLifecycleDescriptor;
use acacia_scripting_core::managed_phase_dispatch::ManagedPhasePacket;
use acacia_scripting_core::script_host::ScriptTypeId;

use super::frame::{ManagedLifecycleFrame, ManagedLifecycleStage};

pub(crate) struct ManagedDeclaredSystem {
    name: String,
    script_type_id: ScriptTypeId,
    stage: ManagedLifecycleStage,
    access: Access,
    packet: ManagedPhasePacket,
}

impl ManagedDeclaredSystem {
    pub(crate) fn new(
        script_type_id: ScriptTypeId,
        stage: ManagedLifecycleStage,
        descriptor: &ManagedLifecycleDescriptor,
    ) -> Self {
        let mut access = Access::new();
        access.add_resource_read(TypeId::of::<ManagedLifecycleFrame>());
        for key in descriptor.reads() {
            access.add_logical_read(*key);
        }
        for key in descriptor.writes() {
            access.add_logical_write(*key);
        }
        Self {
            name: format!("managed::{:?}::{:#018x}", stage, script_type_id.value()),
            script_type_id,
            stage,
            access,
            packet: ManagedPhasePacket::default(),
        }
    }
}

impl System for ManagedDeclaredSystem {
    fn name(&self) -> &str {
        &self.name
    }

    fn access(&self) -> &Access {
        &self.access
    }

    fn run_shared(&mut self, world: WorldAccess<'_>) {
        let frame = world
            .get_resource::<ManagedLifecycleFrame>()
            .expect("managed lifecycle frame resource");
        if frame.is_cancelled() {
            return;
        }
        let Some(callback) = frame.callback() else {
            return;
        };
        let Some(entries) = frame.entries(self.stage, self.script_type_id) else {
            return;
        };
        if entries.is_empty() {
            return;
        }
        let time = frame.time();
        let dispatch = catch_unwind(AssertUnwindSafe(|| {
            world_ptr::with_world_access_blocked(|| {
                with_script_time_snapshot(time, || {
                    self.packet.dispatch(
                        callback,
                        frame.storage_epoch(),
                        self.stage.dispatch_phase(),
                        frame.delta_seconds(),
                        entries,
                    )
                })
            })
            .expect("declared lifecycle phase could not block direct world access")
        }));
        match dispatch {
            Ok((Ok(()), left)) => frame.record_clock_sets(time, left),
            Ok((Err(error), _)) => {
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
