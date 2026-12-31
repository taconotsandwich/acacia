use super::support::{audio_world, hold_inspection_registry};
use acacia_audio::{Audio, AudioInspection, engine::AudioState};
use acacia_audio_ffi::*;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// Reads `handle`'s JSON into `bytes`, offering all of it.
fn read(handle: u64, bytes: &mut [u8]) -> i32 {
    // SAFETY: `bytes` is writable for its length.
    unsafe { acacia_audio_inspection_read(handle, bytes.as_mut_ptr(), bytes.len() as u32) }
}

#[test]
fn inspection_ffi_retains_one_snapshot_across_mutation_and_world_destruction() {
    let _registry = hold_inspection_registry();
    let (mut world, _receiver) = audio_world();
    world.insert_resource(acacia_audio::AudioInput::default());
    let processors = acacia_audio::engine::AudioState::of(&world.resource::<acacia_audio::Audio>())
        .processors()
        .unwrap()
        .clone();
    world.insert_resource(processors);
    let mut handle = 0;
    let (length, mut bytes) = enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_audio_inspection_capture(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_inspection_capture(Out::from(&mut handle)), StatusCode::Ok);
        // SAFETY: a null `out` is a size query; nothing is written.
        let length = unsafe { acacia_audio_inspection_read(handle, std::ptr::null_mut(), 0) };
        assert!(length > 0);
        let mut bytes = vec![123; length as usize];
        assert_eq!(read(handle, &mut bytes[..1]), length);
        assert!(bytes.iter().all(|&byte| byte == 123));
        scope.with_mut(|world| {
            AudioState::of_mut(&mut world.resource_mut::<Audio>())
                .set_master_volume(0.25)
                .unwrap();
        });
        (length, bytes)
    })
    .expect("no world is bound");
    drop(world);
    assert_eq!(read(handle, &mut bytes), length);
    let snapshot = AudioInspection::from_json(&bytes).unwrap();
    assert_eq!(snapshot.master_volume, 1.0);
    assert_eq!(snapshot.sample_memory.limit_bytes, u64::MAX);
    assert_eq!(snapshot.buses[0].path, "Master");
    assert!(snapshot.input.unwrap().sessions.is_empty());
    assert!(snapshot.processors.unwrap().factories.is_empty());
    assert_eq!(acacia_audio_inspection_release(handle), StatusCode::Ok);
    assert_eq!(read(handle, &mut bytes), -1);
    assert_eq!(acacia_audio_inspection_release(handle), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_audio_inspection_capture(Out::from(&mut handle)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn inspection_ffi_bounds_retained_snapshots_and_recovers_capacity_after_release() {
    let _registry = hold_inspection_registry();
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| {
        let mut handles = Vec::new();
        loop {
            let mut handle = 0;
            let status = acacia_audio_inspection_capture(Out::from(&mut handle));
            if status == StatusCode::PoolFull {
                break;
            }
            assert_eq!(status, StatusCode::Ok);
            handles.push(handle);
            assert!(handles.len() <= 16);
        }
        assert!(!handles.is_empty());
        assert_eq!(acacia_audio_inspection_release(handles.pop().unwrap()), StatusCode::Ok);
        let mut handle = 0;
        assert_eq!(acacia_audio_inspection_capture(Out::from(&mut handle)), StatusCode::Ok);
        handles.push(handle);
        for handle in handles {
            assert_eq!(acacia_audio_inspection_release(handle), StatusCode::Ok);
        }
    })
    .expect("no world is bound");
}
