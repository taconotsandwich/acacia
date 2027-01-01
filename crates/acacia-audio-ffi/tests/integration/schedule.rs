use acacia_app::App;
use acacia_audio::{
    Audio, AudioEventDefinition, AudioMixerSettings, AudioPlugin, AudioRenderState, AudioVoiceId, engine::AudioState,
};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_ffi::*;
use acacia_core::AssetId;
use acacia_ffi_abi::Out;
use acacia_loader::{AssetLoaderPlugin, Handle, UntypedHandle};
use acacia_scripting_core::{
    StatusCode,
    assets::{alloc_asset_handle, release_asset_handle},
    ffi::world_ptr::enter_world,
};

use super::support::{kept, make_audio_handle, play, written};

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn schedule(beat: f64) -> u64 {
    written(|out| acacia_audio_clock_schedule_beat(beat, out)).unwrap()
}

fn sample(handle: u64) -> u64 {
    let (status, sample) = kept(u64::MAX, |out| acacia_audio_schedule_read(handle, out));
    assert_eq!(status, StatusCode::Ok);
    sample
}

/// The status `acacia_audio_play` returned and the voice output it left,
/// starting from 99.
fn play_kept(asset: u64, options: &FfiAudioPlayOptions) -> (StatusCode, u32) {
    kept(99, |out| {
        // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
        unsafe {
            acacia_audio_play(
                asset,
                Some(options),
                std::ptr::null(),
                0,
                None,
                std::ptr::null(),
                0,
                None,
                None,
                None,
                std::ptr::null(),
                0,
                out,
            )
        }
    })
}

#[test]
fn retained_schedule_handles_drive_play_and_stop_after_release() {
    let mut app = app();
    enter_world(&mut app.world, |scope| {
        let start = schedule(0.001);
        let stop = schedule(0.002);
        assert_eq!(sample(start), 24);
        let asset = make_audio_handle();
        let options = FfiAudioPlayOptions {
            flags: (1 << 11) | (1 << 16) | (1 << 5),
            start_sample: start,
            looping: 1,
            ..Default::default()
        };
        let voice = play(asset, Some(&options)).unwrap();
        let monitor = scope.with_mut(|world| {
            AudioState::of(&world.resource::<Audio>())
                .voice_monitor(AudioVoiceId::from_raw(voice))
                .unwrap()
        });
        assert_eq!(acacia_audio_voice_stop_at(voice, 1, stop, 0, 0), StatusCode::Ok);
        assert_eq!(acacia_audio_clock_set_bpm(60.0), StatusCode::Ok);
        assert_eq!(sample(start), 24);
        assert_eq!(acacia_audio_schedule_release(start), StatusCode::Ok);
        assert_eq!(acacia_audio_schedule_release(stop), StatusCode::Ok);
        scope.with_mut(|world| AudioState::of(&world.resource::<Audio>()).render(48).unwrap());
        assert_eq!(monitor.read().state, AudioRenderState::Scheduled);
        scope.with_mut(|world| AudioState::of(&world.resource::<Audio>()).render(1).unwrap());
        assert_eq!(monitor.read().state, AudioRenderState::Playing);
        scope.with_mut(|world| AudioState::of(&world.resource::<Audio>()).render(48).unwrap());
        assert_eq!(monitor.read().state, AudioRenderState::Stopped);
        assert_eq!(monitor.read().dsp_sample, 96);
        assert_eq!(play_kept(asset, &options), (StatusCode::InvalidArgument, 99));
        assert_eq!(acacia_audio_schedule_release(start), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn schedule_rejects_invalid_input_and_cross_world_handles() {
    let mut first = app();
    let handle = enter_world(&mut first.world, |_| {
        for beat in [f64::NAN, f64::INFINITY, -1.0] {
            assert_eq!(
                kept(99, |out| acacia_audio_clock_schedule_beat(beat, out)),
                (StatusCode::InvalidArgument, 99)
            );
        }
        assert_eq!(
            acacia_audio_clock_schedule_beat(1.0, Out::null()),
            StatusCode::InvalidArgument
        );
        schedule(1.0)
    })
    .expect("no world is bound");
    drop(first);
    let mut second = app();
    enter_world(&mut second.world, |_| {
        assert_eq!(
            acacia_audio_voice_stop_at(1, 1, handle, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_stop_at(1, 2, handle, 0, 0),
            StatusCode::InvalidArgument
        );
        let asset = make_audio_handle();
        let options = FfiAudioPlayOptions {
            flags: (1 << 11) | (1 << 16),
            start_sample: handle,
            ..Default::default()
        };
        assert_eq!(play_kept(asset, &options), (StatusCode::InvalidArgument, 99));
        assert_eq!(acacia_audio_schedule_release(handle), StatusCode::Ok);
    })
    .expect("no world is bound");
    let (status, out) = kept(99, |out| acacia_audio_clock_schedule_beat(1.0, out));
    assert_ne!(status, StatusCode::Ok);
    assert_eq!(out, 99);
}

#[test]
fn quantized_schedule_drives_playback_after_handle_release_and_tempo_edit() {
    let mut app = app();
    AudioState::of(&app.world.resource::<Audio>()).render(1).unwrap();
    enter_world(&mut app.world, |scope| {
        for (kind, multiple) in [(0, 1), (255, 1), (4, 0), (24, 0)] {
            assert_eq!(
                kept(99, |out| acacia_audio_clock_schedule_quantized(kind, multiple, out)),
                (StatusCode::InvalidArgument, 99)
            );
        }
        assert_eq!(
            acacia_audio_clock_schedule_quantized(1, 1, Out::null()),
            StatusCode::InvalidArgument
        );
        let handle = written(|out| acacia_audio_clock_schedule_quantized(1, 1, out)).unwrap();
        assert_eq!(sample(handle), 24_000);
        let options = FfiAudioPlayOptions {
            flags: (1 << 11) | (1 << 16) | (1 << 5),
            start_sample: handle,
            looping: 1,
            ..Default::default()
        };
        let voice = play(make_audio_handle(), Some(&options)).unwrap();
        let monitor = scope.with_mut(|world| {
            AudioState::of(&world.resource::<Audio>())
                .voice_monitor(AudioVoiceId::from_raw(voice))
                .unwrap()
        });
        assert_eq!(acacia_audio_schedule_release(handle), StatusCode::Ok);
        assert_eq!(acacia_audio_clock_set_bpm(240.0), StatusCode::Ok);
        scope.with_mut(|world| AudioState::of(&world.resource::<Audio>()).render(11_999).unwrap());
        assert_eq!(monitor.read().state, AudioRenderState::Scheduled);
        scope.with_mut(|world| AudioState::of(&world.resource::<Audio>()).render(1).unwrap());
        assert_eq!(monitor.read().state, AudioRenderState::Playing);
    })
    .expect("no world is bound");
}

#[test]
fn quantized_programmer_event_follows_tempo_through_the_runtime_and_existing_abi() {
    let mut app = app();
    AudioState::of(&app.world.resource::<Audio>()).render(1).unwrap();
    let definition: AudioEventDefinition = toml::from_str(
        r#"
name = "quantized"
bus = "Master"
priority = 128
max_instances = 1
stealing = "none"
[instrument]
type = "programmer"
name = "speech"
"#,
    )
    .unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(definition));
    let event = enter_world(&mut app.world, |_| {
        let asset = alloc_asset_handle(UntypedHandle::from_typed(&handle));
        let event = written(|out| acacia_audio_event_create(asset, out)).unwrap();
        release_asset_handle(asset).unwrap();
        assert_eq!(acacia_audio_event_start(event, 23, 1), StatusCode::Ok);
        let clip = make_audio_handle();
        assert_eq!(acacia_audio_event_set_programmer_clip(event, clip), StatusCode::Ok);
        release_asset_handle(clip).unwrap();
        event
    })
    .expect("no world is bound");
    app.update();
    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_audio_clock_set_bpm(240.0), StatusCode::Ok);
    })
    .expect("no world is bound");
    AudioState::of(&app.world.resource::<Audio>()).render(24).unwrap();
    app.update();
    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_audio_event_get_timeline_position(event), 0.0);
    })
    .expect("no world is bound");
    AudioState::of(&app.world.resource::<Audio>()).render(1).unwrap();
    app.update();
    enter_world(&mut app.world, |_| {
        assert!((acacia_audio_event_get_timeline_position(event) - 1.0 / 48_000.0).abs() < 1e-9);
    })
    .expect("no world is bound");
}
