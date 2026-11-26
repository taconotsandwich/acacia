use acacia_audio::{
    AudioLiveCommand, AudioLiveEdit, AudioLiveRequest, AudioLiveResponse, AudioState,
};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;

const TOKEN: &str = "12345678901234567890123456789012";

fn create(token: &str, out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `token` is readable for its length.
    unsafe { acacia_audio_live_session_create(token.as_ptr(), token.len() as u32, out) }
}

fn send(id: u64, bytes: &[u8]) -> StatusCode {
    // SAFETY: `bytes` is readable for its length.
    unsafe { acacia_audio_live_session_process(id, bytes.as_ptr(), bytes.len() as u32) }
}

/// The retained response length `id` reports, without writing anything.
fn required(id: u64) -> i32 {
    // SAFETY: a null `out` is a size query; nothing is written.
    unsafe { acacia_audio_live_session_read(id, std::ptr::null_mut(), 0) }
}

fn read(id: u64, buffer: &mut [u8]) -> i32 {
    // SAFETY: `buffer` is writable for its length.
    unsafe { acacia_audio_live_session_read(id, buffer.as_mut_ptr(), buffer.len() as u32) }
}

fn process(id: u64, command: AudioLiveCommand) -> AudioLiveResponse {
    let bytes = serde_json::to_vec(&AudioLiveRequest {
        id: u64::MAX,
        token: TOKEN.into(),
        command,
    })
    .unwrap();
    assert_eq!(send(id, &bytes), StatusCode::Ok);
    let length = required(id);
    assert!(length > 0);
    let mut buffer = vec![123; length as usize];
    assert_eq!(read(id, &mut buffer[..1]), length);
    assert!(buffer.iter().all(|&v| v == 123));
    assert_eq!(read(id, &mut buffer), length);
    let response: AudioLiveResponse = serde_json::from_slice(&buffer).unwrap();
    assert_eq!(response.id, u64::MAX);
    response
}

#[test]
fn live_update_ffi_reads_do_not_repeat_edits_and_sessions_are_world_owned() {
    let (mut world, receiver) = super::support::audio_world();
    world.insert_resource(acacia_audio::AudioInput::new());
    let processors = world
        .resource::<acacia_audio::AudioState>()
        .processors()
        .unwrap()
        .clone();
    world.insert_resource(processors);
    let mut handle = 0;
    enter_world(&mut world, |scope| {
        assert_eq!(create(TOKEN, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(create(TOKEN, Out::from(&mut handle)), StatusCode::Ok);
        let response = process(handle, AudioLiveCommand::Inspect);
        let acacia_audio::AudioLiveOutcome::Snapshot { snapshot } = &response.outcome else {
            panic!("expected inspection")
        };
        assert!(snapshot.input.as_ref().unwrap().sessions.is_empty());
        assert!(snapshot.processors.as_ref().unwrap().factories.is_empty());
        let before = receiver.len();
        process(
            handle,
            AudioLiveCommand::Edit {
                runtime: response.runtime,
                edit: AudioLiveEdit::MasterVolume { volume: 0.2 },
            },
        );
        assert_eq!(receiver.len(), before + 1);
        let volume = scope.with_mut(|world| world.resource::<AudioState>().master_volume());
        assert_eq!(volume, 0.2);
        assert!(required(handle) > 0);
        assert_eq!(receiver.len(), before + 1);
        assert_eq!(send(handle, b"{}"), StatusCode::InvalidArgument);
        assert_eq!(required(handle), -1);
        process(handle, AudioLiveCommand::Inspect);
        let audio = scope.with_mut(|world| world.remove_resource::<AudioState>().unwrap());
        assert_eq!(send(handle, b"{}"), StatusCode::InvalidArgument);
        assert_eq!(required(handle), -1);
        scope.with_mut(|world| world.insert_resource(audio));
        assert_eq!(acacia_audio_live_release(handle), StatusCode::Ok);
        assert_eq!(
            acacia_audio_live_release(handle),
            StatusCode::InvalidArgument
        );
        assert_eq!(create(TOKEN, Out::from(&mut handle)), StatusCode::Ok);
    })
    .expect("no world is bound");
    drop(world);
    let (mut fresh, _) = super::support::audio_world();
    let length = enter_world(&mut fresh, |_| required(handle)).expect("no world is bound");
    assert_eq!(length, -1);
}

#[test]
fn live_update_ffi_bounds_handle_retention_and_reuses_released_capacity() {
    let (mut world, _) = super::support::audio_world();
    enter_world(&mut world, |_| {
        let mut handles = Vec::new();
        for _ in 0..8 {
            let mut handle = 0;
            assert_eq!(create(TOKEN, Out::from(&mut handle)), StatusCode::Ok);
            handles.push(handle);
        }
        let mut handle = 0;
        assert_eq!(create(TOKEN, Out::from(&mut handle)), StatusCode::PoolFull);
        assert_eq!(handle, 0);
        assert_eq!(
            acacia_audio_live_release(handles.pop().unwrap()),
            StatusCode::Ok
        );
        assert_eq!(create(TOKEN, Out::from(&mut handle)), StatusCode::Ok);
        handles.push(handle);
        for handle in handles {
            assert_eq!(acacia_audio_live_release(handle), StatusCode::Ok);
        }
    })
    .expect("no world is bound");
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_update_ffi_server_closes_on_release_and_world_drop() {
    use std::net::TcpStream;
    let (mut world, _) = super::support::audio_world();
    let options = serde_json::to_vec(&acacia_audio::AudioLiveUpdateOptions::default()).unwrap();
    for release in [true, false] {
        let (address, client) = enter_world(&mut world, |_| {
            let mut handle = 0;
            // SAFETY: `options` is readable for its length.
            let bound = unsafe {
                acacia_audio_live_bind(
                    options.as_ptr(),
                    options.len() as u32,
                    Out::from(&mut handle),
                )
            };
            assert_eq!(bound, StatusCode::Ok);
            // SAFETY: a null `out` is a size query; nothing is written.
            let length = unsafe { acacia_audio_live_status(handle, std::ptr::null_mut(), 0) };
            let mut buffer = vec![0; length as usize];
            // SAFETY: `buffer` is writable for `length` bytes.
            let written =
                unsafe { acacia_audio_live_status(handle, buffer.as_mut_ptr(), length as u32) };
            assert_eq!(written, length);
            let address = serde_json::from_slice::<acacia_audio::AudioLiveUpdateStatus>(&buffer)
                .unwrap()
                .address;
            let client = TcpStream::connect(address).unwrap();
            assert_eq!(acacia_audio_live_poll(handle), StatusCode::Ok);
            if release {
                assert_eq!(acacia_audio_live_release(handle), StatusCode::Ok);
            }
            (address, client)
        })
        .expect("no world is bound");
        if !release {
            drop(world);
            assert!(TcpStream::connect(address).is_err());
            drop(client);
            return;
        }
        assert!(TcpStream::connect(address).is_err());
        drop(client);
    }
}
