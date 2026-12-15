use super::*;
use acacia_scripting_core::abi::Out;
use acacia_tween_ffi::{
    acacia_tween_advance, acacia_tween_definition_create, acacia_tween_definition_play, acacia_tween_definition_release,
};
use core::ptr;

struct Definition(u64);
impl Definition {
    fn fixture() -> Self {
        let bytes = include_bytes!("../../../../acacia-tween/tests/fixtures/clip.json");
        let mut handle = 0_u64;
        assert_eq!(
            // SAFETY: complete fixture and aligned writable output live through the call.
            unsafe { acacia_tween_definition_create(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut handle)) },
            StatusCode::Ok
        );
        assert_ne!(handle, 0);
        Self(handle)
    }

    fn play(&self, bytes: &[u8], observer: u64) -> Result<Lease, StatusCode> {
        let mut id = TweenIdFfi::default();
        // SAFETY: self retains the definition; buffers are valid for the entire call.
        let status =
            unsafe { acacia_tween_definition_play(self.0, bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id)) };
        if status == StatusCode::Ok {
            Ok(Lease::observe(id, observer))
        } else {
            assert_eq!(id, TweenIdFfi::default());
            Err(status)
        }
    }
}
impl Drop for Definition {
    fn drop(&mut self) {
        assert_eq!(acacia_tween_definition_release(self.0), StatusCode::Ok);
    }
}

fn bindings(entity: Entity, callback: u64) -> Vec<u8> {
    let mut bytes = acacia_tween::wire::bindings::TWEEN_BINDING_MAGIC.to_vec();
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(1u32.to_le_bytes());
    bytes.push(4); // Vec3 ValueShape
    bytes.push(0);
    bytes.extend(ffi_entity(entity).0.to_le_bytes());
    bytes.push(1);
    bytes.extend(4u32.to_le_bytes());
    bytes.extend(callback.to_le_bytes());
    bytes
}

#[test]
fn definition_rebinds_across_worlds_and_running_playback_outlives_definition() {
    let definition = Definition::fixture();
    for observer in [10, 20] {
        let mut world = make_world(2);
        let entity = world.spawn();
        world.add_component(entity, Transform3D::identity());
        enter_world(&mut world, |scope| {
            let lease = definition.play(&bindings(entity, observer + 1), observer).unwrap();
            assert_eq!(acacia_tween_advance(0.5, 2, 0), StatusCode::Ok);
            assert_eq!(
                scope.with_mut(|world| world.get_component::<Transform3D>(entity).unwrap().position.x),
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
        })
        .unwrap();
    }
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    enter_world(&mut world, |_scope| {
        let lease = definition.play(&bindings(entity, 31), 30).unwrap();
        drop(definition);
        assert_eq!(acacia_tween_advance(2.5, 2, 0), StatusCode::Ok);
        assert_eq!(lease.snapshot().outcome, acacia_tween::TweenOutcome::Completed as u8);
        assert_eq!(drain().len(), 3);
    })
    .unwrap();
}

#[test]
fn invalid_and_unused_bindings_transfer_no_callbacks_or_playback() {
    let definition = Definition::fixture();
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    enter_world(&mut world, |scope| {
        for mutate in [
            |v: &mut Vec<u8>| {
                v[31..39].copy_from_slice(&0u64.to_le_bytes());
            },
            |v: &mut Vec<u8>| {
                v[27..31].copy_from_slice(&999u32.to_le_bytes());
            },
            |v: &mut Vec<u8>| {
                v[16] = 0;
            },
            |v: &mut Vec<u8>| {
                v[17] = 255;
            },
            |v: &mut Vec<u8>| {
                v[8..12].copy_from_slice(&2u32.to_le_bytes());
            },
            |v: &mut Vec<u8>| {
                v[4..8].copy_from_slice(&2u32.to_le_bytes());
            },
        ] {
            let mut wire = bindings(entity, 2);
            mutate(&mut wire);
            assert!(definition.play(&wire, 1).is_err());
            assert_eq!(
                scope.with_mut(|world| world.resource::<TweenRuntime>().active_count()),
                0
            );
            assert!(drain().is_empty());
        }
        let lease = definition.play(&bindings(entity, 2), 1).unwrap();
        assert_eq!(lease.control(2, 0.), StatusCode::Ok);
        assert_eq!(drain().len(), 2);
    })
    .unwrap();
}

#[test]
fn prepared_definition_boundaries_reject_null_and_oversized_inputs() {
    let definition = Definition::fixture();
    let mut output = 0_u64;
    let mut id = TweenIdFfi::default();
    // SAFETY: invalid null/oversized inputs must be rejected before dereference;
    // the valid definition is retained and output is aligned writable storage.
    unsafe {
        assert_eq!(
            acacia_tween_definition_create(ptr::null(), 1, Out::from(&mut output)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_create(b"{}".as_ptr(), u32::MAX, Out::from(&mut output)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_play(0, ptr::null(), 0, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_play(u64::MAX, ptr::null(), 0, Out::from(&mut id)),
            StatusCode::InvalidHandle
        );
        assert_eq!(
            acacia_tween_definition_play(definition.0, ptr::null(), 1, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_definition_play(definition.0, b"{}".as_ptr(), u32::MAX, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(acacia_tween_definition_release(0), StatusCode::InvalidArgument);
    assert_eq!(acacia_tween_definition_release(u64::MAX), StatusCode::InvalidHandle);
    let released = definition.0;
    drop(definition);
    assert_eq!(acacia_tween_definition_release(released), StatusCode::InvalidHandle);
    // SAFETY: zero-length bindings slice is valid; stale handle is rejected.
    unsafe {
        assert_eq!(
            acacia_tween_definition_play(released, ptr::null(), 0, Out::from(&mut id)),
            StatusCode::InvalidHandle
        );
    }
    assert_eq!(output, 0);
}
