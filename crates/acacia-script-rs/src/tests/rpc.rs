#[cfg(not(feature = "std"))]
use crate::test_prelude::*;

use super::*;
use crate::__private::{
    AuthoredFieldError, AuthoredScriptFields, DeserializeFields, Probe, RpcSlot,
};
use crate::registry::records::ScriptRecord;
use crate::test_support::{cid_of, record, registry_of, script, stage, world_with_columns};
use crate::{NativeScriptRegistry, ScriptTypeId, attach_pending_native_scripts};
use acacia_ecs::{Entity, World};

const NAME: &str = "test_game::RpcActor";

#[derive(Clone, Default)]
struct RpcActor {
    calls: usize,
}

impl DeserializeFields for RpcActor {
    fn acacia_deserialize_fields(
        &mut self,
        _: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl ScriptRpcMethods for RpcActor {
    fn rpc_methods() -> &'static [ScriptRpcMethod] {
        &[]
    }

    fn invoke_rpc(
        &mut self,
        ctx: &mut ScriptCtx<'_>,
        method: u64,
        arguments: &[u8],
    ) -> Result<(), ScriptRpcInvocationError> {
        if method != 7 {
            return Err(ScriptRpcInvocationError::UnknownMethod);
        }
        match arguments {
            [0] => self.calls += 1,
            [1] => ctx.destroy(ctx.entity()),
            [2] => {
                ctx.destroy(ctx.entity());
                panic!("RPC fixture callback failure");
            }
            [3] => {
                ctx.destroy(ctx.entity());
                return Err(ScriptRpcInvocationError::InvalidArguments);
            }
            _ => return Err(ScriptRpcInvocationError::InvalidArguments),
        }
        Ok(())
    }
}

fn rpc_record() -> ScriptRecord {
    let mut record = record!(RpcActor, NAME);
    record.rpc_methods = Box::leak(Box::new([ScriptRpcMethod {
        id: 7,
        script_type: ScriptTypeId::from_name(NAME).0,
        signature: 9,
        direction: ScriptRpcDirection::Server,
        require_owner: true,
        predict: false,
    }]));
    record.invoke_rpc = Probe::<RpcActor>(core::marker::PhantomData).rpc_slot().1;
    record
}

fn fixture() -> (World, NativeScriptRegistry, Entity) {
    let mut registry = registry_of(&[rpc_record()]);
    let mut world = world_with_columns(&mut registry);
    let entity = world.spawn();
    stage(&mut world, entity, &[(NAME, b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    (world, registry, entity)
}

fn invoke(
    world: &mut World,
    registry: &NativeScriptRegistry,
    entity: Entity,
    arguments: &[u8],
) -> bool {
    invoke_native_rpc(
        world,
        registry,
        entity,
        ScriptTypeId::from_name(NAME),
        7,
        arguments,
    )
}

#[test]
fn rpc_dispatch_uses_the_live_instance_and_releases_its_borrow_before_flush() {
    let (mut world, registry, entity) = fixture();
    assert!(invoke(&mut world, &registry, entity, &[0]));
    assert_eq!(
        script::<RpcActor>(&world, entity, cid_of(&registry, NAME)).calls,
        1
    );
    assert!(invoke(&mut world, &registry, entity, &[1]));
    assert!(!world.is_alive(entity));
    assert!(!invoke(&mut world, &registry, entity, &[0]));
}

#[test]
fn rpc_failure_discards_deferred_commands_and_next_call_can_run() {
    let (mut world, registry, entity) = fixture();
    #[cfg(feature = "std")]
    let faults = alloc::sync::Arc::new(core::sync::atomic::AtomicUsize::new(0));
    #[cfg(feature = "std")]
    let _observer = {
        let faults = alloc::sync::Arc::clone(&faults);
        crate::diagnostics::install_fault_observer(
            &mut world,
            alloc::sync::Arc::new(move |fault| {
                assert_eq!(fault.script_name, NAME);
                assert_eq!(fault.callback, "RPC");
                assert_eq!(fault.entity, entity);
                faults.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
            }),
        )
    };
    for arguments in [&[2][..], &[3][..], &[][..]] {
        assert!(!invoke(&mut world, &registry, entity, arguments));
        assert!(world.is_alive(entity));
        assert!(!acacia_scripting_core::script_commands::is_deferred());
    }
    #[cfg(feature = "std")]
    assert_eq!(faults.load(core::sync::atomic::Ordering::SeqCst), 3);
    assert!(invoke(&mut world, &registry, entity, &[0]));
    assert_eq!(
        script::<RpcActor>(&world, entity, cid_of(&registry, NAME)).calls,
        1
    );
}

#[test]
fn nested_rpc_failure_preserves_outer_commands_and_success_waits_for_outer_flush() {
    use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
    let (mut world, registry, entity) = fixture();
    let mut outer = DeferredWorldScope::enter(&mut world);
    assert!(!invoke(outer.world(), &registry, entity, &[2]));
    assert!(invoke(outer.world(), &registry, entity, &[1]));
    assert!(outer.world().is_alive(entity));
    outer.commit();
    flush_core_commands(&mut world);
    assert!(!world.is_alive(entity));
}

#[test]
fn rpc_registry_rejects_malformed_dispatch_metadata() {
    for invalid in 0..6 {
        let mut record = rpc_record();
        let mut methods = record.rpc_methods.to_vec();
        match invalid {
            0 => record.invoke_rpc = None,
            1 => methods[0].script_type ^= 1,
            2 => methods[0].id = 0,
            3 => methods[0].signature = 0,
            4 => methods[0].direction = ScriptRpcDirection::Client,
            5 => methods.push(methods[0]),
            _ => unreachable!(),
        }
        record.rpc_methods = Box::leak(methods.into_boxed_slice());
        assert!(
            NativeScriptRegistry::new()
                .register_records(&[record], None)
                .is_err()
        );
    }
}

#[test]
fn rpc_dispatch_rejects_unregistered_methods_and_absent_attachments() {
    let (mut world, registry, entity) = fixture();
    assert!(!invoke_native_rpc(
        &mut world,
        &registry,
        entity,
        ScriptTypeId::from_name(NAME),
        8,
        &[0]
    ));
    let absent = world.spawn();
    assert!(!invoke(&mut world, &registry, absent, &[0]));
    assert_eq!(
        script::<RpcActor>(&world, entity, cid_of(&registry, NAME)).calls,
        0
    );
}
