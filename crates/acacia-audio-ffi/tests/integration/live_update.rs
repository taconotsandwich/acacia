use super::support::{audio_world, hold_inspection_registry};
use acacia_audio::{Audio, AudioInspection, AudioLiveEdit, AudioLiveEditResult, engine::AudioState};
use acacia_audio_ffi::*;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn required(id: u64) -> i32 {
    // SAFETY: a null `out` is a size query; nothing is written.
    unsafe { acacia_audio_inspection_read(id, std::ptr::null_mut(), 0) }
}

fn read(id: u64, buffer: &mut [u8]) -> i32 {
    // SAFETY: `buffer` is writable for its length.
    unsafe { acacia_audio_inspection_read(id, buffer.as_mut_ptr(), buffer.len() as u32) }
}

fn read_bytes(handle: u64) -> Vec<u8> {
    let length = required(handle);
    assert!(length > 0);
    let mut buffer = vec![123; length as usize];
    assert_eq!(read(handle, &mut buffer[..1]), length);
    assert!(buffer.iter().all(|&v| v == 123));
    assert_eq!(read(handle, &mut buffer), length);
    buffer
}

fn inspect() -> AudioInspection {
    let mut handle = 0;
    assert_eq!(acacia_audio_inspection_capture(Out::from(&mut handle)), StatusCode::Ok);
    let bytes = read_bytes(handle);
    assert_eq!(acacia_audio_inspection_release(handle), StatusCode::Ok);
    AudioInspection::from_json(&bytes).unwrap()
}

fn command(edit: &AudioLiveEdit) -> AudioLiveEditResult {
    let bytes = serde_json::to_vec(edit).unwrap();
    let mut handle = 0;
    // SAFETY: `bytes` is readable for its length.
    let status = unsafe { acacia_audio_inspection_command(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut handle)) };
    assert_eq!(status, StatusCode::Ok);
    let reply = read_bytes(handle);
    assert_eq!(acacia_audio_inspection_release(handle), StatusCode::Ok);
    serde_json::from_slice(&reply).unwrap()
}

#[test]
fn inspection_ffi_reads_and_commands_match_world_resources() {
    let _registry = hold_inspection_registry();
    let (mut world, receiver) = audio_world();
    world.insert_resource(acacia_audio::AudioInput::default());
    let processors = acacia_audio::engine::AudioState::of(&world.resource::<acacia_audio::Audio>())
        .processors()
        .unwrap()
        .clone();
    world.insert_resource(processors);
    enter_world(&mut world, |scope| {
        let mut null_handle = 0;
        let _ = &mut null_handle;
        assert_eq!(
            acacia_audio_inspection_capture(Out::null()),
            StatusCode::InvalidArgument
        );
        // SAFETY: empty command buffer fails cleanly.
        let status = unsafe { acacia_audio_inspection_command(std::ptr::null(), 0, Out::from(&mut null_handle)) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let snapshot = inspect();
        assert!(snapshot.input.as_ref().unwrap().sessions.is_empty());
        assert!(snapshot.processors.as_ref().unwrap().factories.is_empty());

        let before = receiver.len();
        let result = command(&AudioLiveEdit::MasterVolume { volume: 0.2 });
        assert!(matches!(result, AudioLiveEditResult::Accepted));
        assert_eq!(receiver.len(), before + 1);
        let volume = scope.with_mut(|world| AudioState::of(&world.resource::<Audio>()).master_volume());
        assert_eq!(volume, 0.2);

        let after = inspect();
        assert_eq!(after.master_volume, 0.2);

        let audio = scope.with_mut(|world| world.remove_resource::<Audio>().unwrap());
        let invalid = serde_json::to_vec(&AudioLiveEdit::MasterVolume { volume: 0.5 }).unwrap();
        let mut handle = 0;
        // SAFETY: `invalid` is readable for its length.
        let status =
            unsafe { acacia_audio_inspection_command(invalid.as_ptr(), invalid.len() as u32, Out::from(&mut handle)) };
        assert_eq!(status, StatusCode::InvalidArgument);
        scope.with_mut(|world| world.insert_resource(audio));
    })
    .expect("no world is bound");
}

#[test]
fn inspection_ffi_bounds_handle_retention_and_reuses_released_capacity() {
    let _registry = hold_inspection_registry();
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| {
        let mut handles = Vec::new();
        for _ in 0..16 {
            let mut handle = 0;
            assert_eq!(acacia_audio_inspection_capture(Out::from(&mut handle)), StatusCode::Ok);
            handles.push(handle);
        }
        let mut handle = 0;
        assert_eq!(
            acacia_audio_inspection_capture(Out::from(&mut handle)),
            StatusCode::PoolFull
        );
        assert_eq!(handle, 0);
        assert_eq!(acacia_audio_inspection_release(handles.pop().unwrap()), StatusCode::Ok);
        assert_eq!(acacia_audio_inspection_capture(Out::from(&mut handle)), StatusCode::Ok);
        handles.push(handle);
        for handle in handles {
            assert_eq!(acacia_audio_inspection_release(handle), StatusCode::Ok);
        }
    })
    .expect("no world is bound");
}
