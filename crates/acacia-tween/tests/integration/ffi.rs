use acacia_core::Entity;
use acacia_ecs::{World, transform3d::LocalTransform3D};
#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{
    FfiEntity, StatusCode, domain_ffi::unregistered_domain_ffi_exports_excluding,
    ffi::world_ptr::enter_world,
};
use acacia_tween::{
    TweenPlugin,
    ffi::{DOMAIN_FFI_EXPORTS, TweenIdFfi},
    runtime::TweenRuntime,
};
use std::path::Path;

mod binding;
mod capacity;
mod definition;
mod dispatch;
mod lifecycle;
mod playback;
mod session;
mod validation;
mod wait;

fn ffi_entity(entity: Entity) -> FfiEntity {
    FfiEntity((u64::from(entity.generation()) << 32) | u64::from(entity.index()))
}
fn make_world(capacity: u32) -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    TweenPlugin::initialize(&mut world, capacity).unwrap();
    world
}
fn position(entity: Entity) -> serde_json::Value {
    serde_json::json!({"version":1,"nodes":[{"parent":-1,"at":0,"kind":0,"duration":1,
        "settings":{"ease":0,"cycles":1,"cycle_mode":0,"delay":0,"time_scale":1,"clock":2,"update_phase":0,"conflict":0},
        "target":{"entity":ffi_entity(entity).0,"transform":1},"value_kind":2,"to":[10,0,0,0]}]})
}

struct Lease(*mut u8);
impl Lease {
    fn play(wire: &serde_json::Value, observer: u64) -> Result<Self, StatusCode> {
        let bytes = serde_json::to_vec(wire).unwrap();
        let mut id = TweenIdFfi::default();
        // SAFETY: the complete byte slice and writable output remain alive throughout.
        let status = unsafe {
            acacia_tween::ffi::acacia_tween_clip_play(
                bytes.as_ptr(),
                bytes.len() as u32,
                Out::from(&mut id),
            )
        };
        if status == StatusCode::Ok {
            Ok(Self::observe(id, observer))
        } else {
            assert_eq!(id, TweenIdFfi::default());
            Err(status)
        }
    }
    /// Observe a live playback the way the managed bridge does.
    fn observe(id: TweenIdFfi, observer: u64) -> Self {
        let mut pointer = std::ptr::null_mut();
        assert_eq!(
            acacia_tween::ffi::acacia_tween_playback_observe(
                id.session,
                id.index,
                id.generation,
                observer,
                Out::from(&mut pointer),
            ),
            StatusCode::Ok
        );
        assert!(!pointer.is_null());
        Self(pointer)
    }
    fn control(&self, operation: u8, value: f64) -> StatusCode {
        let snapshot = self.snapshot();
        acacia_tween::ffi::acacia_tween_playback_control(
            snapshot.session,
            snapshot.index,
            snapshot.generation,
            operation,
            value,
        )
    }
    fn snapshot(&self) -> acacia_tween::ffi::TweenSnapshotFfi {
        let (status, snapshot) = acacia_scripting_core::abi::out_value(|output| {
            // SAFETY: this wrapper retains its owned lease throughout the read.
            unsafe { acacia_tween::ffi::acacia_tween_lease_snapshot(self.0, output) }
        });
        assert_eq!(status, StatusCode::Ok);
        snapshot
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        // SAFETY: Drop transfers this wrapper's unique ownership exactly once.
        unsafe {
            assert_eq!(
                acacia_tween::ffi::acacia_tween_lease_release(self.0),
                StatusCode::Ok
            );
        }
    }
}

fn drain() -> Vec<acacia_tween::ffi::TweenCompletedFfi> {
    use acacia_tween::ffi::{
        TweenCompletedFfi, acacia_tween_dispatch, acacia_tween_drain_completions,
    };
    assert_eq!(acacia_tween_dispatch(), StatusCode::Ok);
    let mut records = vec![
        TweenCompletedFfi {
            tween_id_index: 0,
            tween_id_generation: 0,
            entity: 0,
            callback_id: 0,
            invoke: 0,
            value_kind: 0,
            value_x: 0.,
            value_y: 0.,
            value_z: 0.,
            value_w: 0.,
        };
        16
    ];
    let mut count = 0;
    // SAFETY: the vector and count provide writable storage of the advertised size.
    unsafe {
        assert_eq!(
            acacia_tween_drain_completions(records.as_mut_ptr(), 16, Out::from(&mut count)),
            StatusCode::Ok
        );
    }
    records.truncate(count as usize);
    records
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let fixture_sources = source_root.join("ffi/fixtures");
    let unregistered = unregistered_domain_ffi_exports_excluding(
        &source_root,
        &[fixture_sources.as_path()],
        &DOMAIN_FFI_EXPORTS,
    )
    .expect("the tween sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered tween FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "tween");
}
