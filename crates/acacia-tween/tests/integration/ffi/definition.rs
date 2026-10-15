use super::*;
use acacia_tween::ffi::{
    acacia_tween_advance, acacia_tween_definition_create, acacia_tween_definition_play,
    acacia_tween_definition_release,
};
use core::ptr;

struct Definition(*mut u8);
impl Definition {
    fn fixture() -> Self {
        let bytes = include_bytes!("../../fixtures/clip_v1.json");
        let mut pointer = ptr::null_mut();
        // SAFETY: complete fixture and aligned writable output live through the call.
        assert_eq!(
            unsafe {
                acacia_tween_definition_create(bytes.as_ptr(), bytes.len() as u32, &mut pointer)
            },
            StatusCode::Ok
        );
        Self(pointer)
    }

    fn play(&self, wire: &serde_json::Value, observer: u64) -> Result<Lease, StatusCode> {
        let bytes = serde_json::to_vec(wire).unwrap();
        let mut pointer = ptr::null_mut();
        // SAFETY: self retains the definition; buffers are valid for the entire call.
        let status = unsafe {
            acacia_tween_definition_play(
                self.0,
                bytes.as_ptr(),
                bytes.len() as u32,
                observer,
                &mut pointer,
            )
        };
        if status == StatusCode::Ok {
            Ok(Lease(pointer))
        } else {
            assert!(pointer.is_null());
            Err(status)
        }
    }
}
impl Drop for Definition {
    fn drop(&mut self) {
        // SAFETY: transfers exactly this wrapper's owned definition once.
        assert_eq!(
            unsafe { acacia_tween_definition_release(self.0) },
            StatusCode::Ok
        );
    }
}

fn bindings(entity: Entity, callback: u64) -> serde_json::Value {
    serde_json::json!({"targets":[{"name":"position","kind":2,
        "target":{"entity":ffi_entity(entity).0,"transform":1}}],
        "callbacks":[{"name":"arrived","id":callback}]})
}

#[test]
fn definition_rebinds_across_worlds_and_running_playback_outlives_definition() {
    let definition = Definition::fixture();
    for observer in [10, 20] {
        let mut world = make_world(2);
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());
        let _guard = enter(&mut world);
        let lease = definition
            .play(&bindings(entity, observer + 1), observer)
            .unwrap();
        assert_eq!(acacia_tween_advance(0.5, 2, 0), StatusCode::Ok);
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
                .x,
            2.5
        );
        assert_eq!(lease.control(4, 0.), StatusCode::Ok);
        let records = drain();
        assert_eq!(
            records
                .iter()
                .filter(|r| r.callback_id == observer + 1 && r.invoke == 2)
                .count(),
            1
        );
        assert_eq!(
            records
                .iter()
                .filter(|r| r.callback_id == observer + 1 && r.invoke == 0)
                .count(),
            1
        );
        assert_eq!(
            records
                .iter()
                .filter(|r| r.callback_id == observer && r.invoke == 4)
                .count(),
            1
        );
    }
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let _guard = enter(&mut world);
    let lease = definition.play(&bindings(entity, 31), 30).unwrap();
    drop(definition);
    assert_eq!(acacia_tween_advance(2.5, 2, 0), StatusCode::Ok);
    assert_eq!(
        lease.snapshot().outcome,
        acacia_tween::TweenOutcome::Completed as u8
    );
    assert_eq!(drain().len(), 3);
}

#[test]
fn invalid_and_unused_bindings_transfer_no_callbacks_or_playback() {
    let definition = Definition::fixture();
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let _guard = enter(&mut world);
    for mutate in [
        |v: &mut serde_json::Value| {
            v["callbacks"][0]["id"] = 0.into();
        },
        |v: &mut serde_json::Value| {
            v["callbacks"][0]["id"] = 1.into();
        },
        |v: &mut serde_json::Value| {
            v["callbacks"][0]["name"] = "unused".into();
        },
        |v: &mut serde_json::Value| {
            v["targets"][0]["kind"] = 0.into();
        },
        |v: &mut serde_json::Value| {
            v["targets"][0]["target"] = serde_json::json!({"name":"unresolved"});
        },
        |v: &mut serde_json::Value| {
            v["callbacks"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"name":"extra","id":3}));
        },
        |v: &mut serde_json::Value| {
            v["targets"].as_array_mut().unwrap().push(serde_json::json!({"name":"extra","kind":0,"target":{"output":50,"output_callback":3}}));
        },
    ] {
        let mut wire = bindings(entity, 2);
        mutate(&mut wire);
        assert!(definition.play(&wire, 1).is_err());
        assert_eq!(world.resource::<TweenRuntime>().active_count(), 0);
        assert!(drain().is_empty());
    }
    let lease = definition.play(&bindings(entity, 2), 1).unwrap();
    assert_eq!(lease.control(2, 0.), StatusCode::Ok);
    assert_eq!(drain().len(), 2);
}

#[test]
fn prepared_definition_boundaries_reject_null_and_oversized_inputs() {
    let definition = Definition::fixture();
    let mut output = ptr::null_mut();
    // SAFETY: invalid null/oversized inputs must be rejected before dereference;
    // the valid definition is retained and output is aligned writable storage.
    unsafe {
        assert_eq!(
            acacia_tween_definition_create(ptr::null(), 1, &mut output),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_create(b"{}".as_ptr(), u32::MAX, &mut output),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_play(ptr::null(), ptr::null(), 0, 1, &mut output),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_play(definition.0, ptr::null(), 1, 1, &mut output),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_play(definition.0, b"{}".as_ptr(), u32::MAX, 1, &mut output),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_release(ptr::null_mut()),
            StatusCode::Ok
        );
    }
    assert!(output.is_null());
}
