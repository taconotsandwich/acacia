//! Provenance pins for the exclusive dispatch primitive.
//!
//! `invoke_callback` hands a thunk two pointers: the script instance and a
//! `ScriptCtx` over the same world. Both derive from one shared `WorldAccess`,
//! formed from the dispatcher's `&mut World` before anything else and never
//! re-borrowed uniquely afterwards, so the thunk's write through the instance
//! happens under provenance that is still live. The first pin drives the real
//! primitive with a script whose callback goes through the world via the
//! context *before* writing its own instance - the order the aliasing model
//! cares about - and reads the write back from the world afterwards. The
//! second pins the constructor's shape, so a unique world borrow cannot creep
//! back into `ScriptCtx::new`.

use core::mem::ManuallyDrop;

use acacia_ecs::{Component, ComponentTypeId, Entity, Name, World, WorldAccess};
use acacia_scripting_core::ScriptTypeId;

use crate::__private::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields};
use crate::callbacks::Update;
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::invoke::{invoke_callback, FrameTiming};
use crate::mask::Callback;
use crate::test_support::{cid_of, record, registry_of, script, world_with_columns};

const SCRIPT: &str = "test_game::Prober";

/// An engine component on a second node, for the callback to write through
/// the context while the instance pointer is live.
#[derive(Default, Clone)]
struct Bump(u32);

impl Component for Bump {
    fn name() -> &'static str {
        "Bump"
    }
}

/// The script under dispatch. `update` reaches the world through the context
/// first - a liveness read, a name lookup, a component write on the other
/// node - and writes its own fields last, after the context has been through
/// the world.
#[derive(Default, Clone)]
struct Prober {
    ticks: u32,
    delta_time: f32,
    saw_self_alive: bool,
    bumped_other: bool,
}

impl DeserializeFields for Prober {
    fn acacia_deserialize_fields(
        &mut self,
        _f: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Update for Prober {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let alive = cx.is_alive(cx.entity());
        let other = cx
            .find_node("other")
            .expect("the fixture names the other node");
        let bumped = match cx.get_on_mut::<Bump>(other) {
            Some(bump) => {
                bump.0 += 1;
                true
            }
            None => false,
        };
        self.ticks += 1;
        self.delta_time = cx.delta_time();
        self.saw_self_alive = alive;
        self.bumped_other = bumped;
    }
}

/// Byte-move a default `T` into `entity`'s script column `cid`, the move the
/// attach pass performs.
fn attach_default<T: Default>(world: &mut World, entity: Entity, cid: ComponentTypeId) {
    let value = ManuallyDrop::new(T::default());
    let ptr = (&*value as *const T).cast::<u8>();
    // SAFETY: `ptr` addresses `size_of::<T>()` bytes of a valid `T`; the column
    // takes ownership of the moved bytes, and `ManuallyDrop` keeps this copy
    // from dropping them again.
    unsafe {
        let bytes = core::slice::from_raw_parts(ptr, core::mem::size_of::<T>());
        world
            .add_component_by_id(entity, cid, bytes)
            .expect("the script column is registered");
    }
}

#[test]
fn invoke_callback_writes_the_instance_under_the_shared_provenance_of_the_context() {
    let records = [record!(Prober, SCRIPT)];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, SCRIPT);
    let thunk = registry
        .get(ScriptTypeId::from_name(SCRIPT))
        .expect("registered")
        .callback(Callback::Update)
        .expect("Prober implements Update");
    let seams = registry.seams();
    world.register_component::<Name>("Name");
    world.register_component::<Bump>("Bump");
    let other = world.spawn();
    world.add_component(other, Name("other".into()));
    world.add_component(other, Bump(0));
    let entity = world.spawn();
    attach_default::<Prober>(&mut world, entity, cid);
    let timing = FrameTiming {
        delta_time: 0.25,
        fixed_delta_time: 0.02,
        elapsed: 3.0,
    };

    for expected_ticks in 1..=3 {
        let ran = invoke_callback(
            &mut world,
            &seams,
            entity,
            cid,
            thunk,
            timing,
            SCRIPT,
            Callback::Update,
        );
        assert!(ran, "the callback runs to completion");
        // SAFETY: `cid` is `Prober`'s column and `entity` carries it.
        let prober = unsafe { script::<Prober>(&world, entity, cid) };
        assert_eq!(
            prober.ticks, expected_ticks,
            "the instance write is visible on the world"
        );
        assert_eq!(prober.delta_time, 0.25);
        assert!(prober.saw_self_alive);
        assert!(prober.bumped_other);
        let bump = world.get_component::<Bump>(other).expect("Bump attached");
        assert_eq!(bump.0, expected_ticks, "the context's write landed too");
    }
}

/// `ScriptCtx::new` takes a shared `WorldAccess`, never a unique world borrow:
/// coercing the constructor to this pointer type is the pin, and a `&mut World`
/// parameter would fail to compile here.
fn assert_takes_world_access(
    _: fn(Entity, f32, f32, f64, WorldAccess<'_>, &ScriptSeams) -> ScriptCtx,
) {
}

#[test]
fn script_ctx_new_takes_shared_world_access_not_a_unique_borrow() {
    assert_takes_world_access(ScriptCtx::new);

    // Shared access is also enough to build a working context: a world nothing
    // holds uniquely, reached through the context for a liveness read.
    let world = World::new();
    let seams = ScriptSeams::default();
    let entity = Entity::new(7, 1);
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );
    assert!(!ctx.is_alive(entity));
}
