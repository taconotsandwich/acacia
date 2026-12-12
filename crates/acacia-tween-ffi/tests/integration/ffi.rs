use acacia_core::Entity;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{
    FfiEntity, StatusCode, domain_ffi::unregistered_domain_ffi_exports, ffi::world_ptr::enter_world,
};
use acacia_tween::{TweenPlugin, runtime::TweenRuntime};
use acacia_tween_ffi::{DOMAIN_FFI_EXPORTS, TweenIdFfi};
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
    serde_json::json!({"version": acacia_tween::wire::TWEEN_CLIP_VERSION,
        "nodes":[{"parent":-1,"at":0,"kind":0,"duration":1,
        "settings":{"ease":"Linear","cycles":1,"cycle_mode":0,"delay":0,"time_scale":1,"clock":2,"update_phase":0,"conflict":0},
        "target":{"entity":ffi_entity(entity).0,"transform":1},"to":{"vec3":[10,0,0]}}]})
}

struct Lease(*mut u8);
impl Lease {
    fn play(wire: &serde_json::Value, observer: u64) -> Result<Self, StatusCode> {
        let bytes = serde_json::to_vec(wire).unwrap();
        let mut id = TweenIdFfi::default();
        // SAFETY: the complete byte slice and writable output remain alive throughout.
        let status =
            unsafe { acacia_tween_ffi::acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id)) };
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
            acacia_tween_ffi::acacia_tween_playback_observe(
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
        acacia_tween_ffi::acacia_tween_playback_control(
            snapshot.session,
            snapshot.index,
            snapshot.generation,
            operation,
            value,
        )
    }
    fn snapshot(&self) -> acacia_tween_ffi::TweenSnapshotFfi {
        let (status, snapshot) = acacia_scripting_core::abi::out_value(|output| {
            // SAFETY: this wrapper retains its owned lease throughout the read.
            unsafe { acacia_tween_ffi::acacia_tween_lease_snapshot(self.0, output) }
        });
        assert_eq!(status, StatusCode::Ok);
        snapshot
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        // SAFETY: Drop transfers this wrapper's unique ownership exactly once.
        unsafe {
            assert_eq!(acacia_tween_ffi::acacia_tween_lease_release(self.0), StatusCode::Ok);
        }
    }
}

struct TweenCompletedRecord {
    callback_id: u64,
    invoke: u8,
}

fn drain() -> Vec<TweenCompletedRecord> {
    use acacia_events::{DRAIN_FLAG_ADVANCE_CURSOR, EventBlock, EventId, FfiEngineEvent, FfiEngineEventBatchInfo};
    use acacia_scripting_core::ffi::events::acacia_events_drain;
    use acacia_tween_ffi::acacia_tween_dispatch;

    assert_eq!(acacia_tween_dispatch(), StatusCode::Ok);
    let mut events = vec![FfiEngineEvent::default(); 64];
    let mut info = FfiEngineEventBatchInfo::default();
    // SAFETY: valid writable slice of FfiEngineEvent and aligned Out info storage.
    unsafe {
        assert_eq!(
            acacia_events_drain(
                EventBlock::TWEEN_MASK,
                0,
                0,
                DRAIN_FLAG_ADVANCE_CURSOR,
                events.as_mut_ptr(),
                events.len() as i32,
                std::ptr::null_mut(),
                0,
                Out::from(&mut info),
            ),
            StatusCode::Ok
        );
    }
    events.truncate(info.read_count as usize);
    events
        .into_iter()
        .filter(|e| {
            matches!(
                EventId(e.event_id),
                EventId::TWEEN_CALLBACK | EventId::TWEEN_OUTPUT | EventId::TWEEN_RELEASE | EventId::TWEEN_OBSERVER
            )
        })
        .map(|e| TweenCompletedRecord {
            callback_id: e.subject_u64,
            invoke: if EventId(e.event_id) == EventId::TWEEN_OUTPUT {
                5
            } else {
                e.u32_0 as u8
            },
        })
        .collect()
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut unregistered =
        unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS).expect("the tween sources are readable");
    unregistered.sort();
    let expected: Vec<&str> = match (
        cfg!(feature = "test-fixtures"),
        cfg!(all(feature = "camera-2d", feature = "camera-3d")),
    ) {
        (true, true) => Vec::new(),
        (true, false) => vec![
            "acacia_test_tween_camera_create",
            "acacia_test_tween_camera_resize",
            "acacia_test_tween_camera_zoom",
        ],
        (false, _) => vec![
            "acacia_test_tween_camera_create",
            "acacia_test_tween_camera_resize",
            "acacia_test_tween_camera_zoom",
            "acacia_test_tween_host_dispatch",
            "acacia_test_tween_native_output_failure",
        ],
    };
    assert_eq!(unregistered, expected, "unregistered tween FFI exports");
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "tween");
}
