use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::RawId as _;
use acacia_audio::{AudioClip, AudioCommand, AudioMixerSettings, AudioPlayOptions, AudioVoiceId, engine::AudioState};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_tween::engine::WorldTween;
use acacia_tween::{TweenClip, TweenError, TweenTarget};

fn install(world: &mut World) -> (AudioVoiceId, crossbeam_channel::Receiver<AudioCommand>) {
    let (tx, rx) = crossbeam_channel::bounded(4096);
    let mut state = AudioState::new(tx, &AudioMixerSettings::default());
    let clip = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = state.play(&clip, &AudioPlayOptions::default()).unwrap();
    world.insert_resource(state.into_audio());
    (voice, rx)
}
#[test]
fn raw_bridge_rejects_incompatible_adapter_types_values_and_ambiguous_descriptors() {
    use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
    use acacia_tween_ffi::{acacia_tween_clip_play, acacia_tween_last_error};
    use serde_json::json;
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let named = TweenClip::to(TweenTarget::<f32>::named("voice").unwrap(), 0., 1., Default::default()).unwrap();
    let base: serde_json::Value =
        serde_json::from_slice(&acacia_tween::engine::clip_serialize(&named).unwrap()).unwrap();
    for (case, expected) in [
        (0, TweenError::TypeMismatch),
        (1, TweenError::InvalidValue),
        (2, TweenError::InvalidValue),
        (3, TweenError::InvalidComposition),
        (4, TweenError::MissingBinding),
    ] {
        let mut data = base.clone();
        let node = &mut data["nodes"][0];
        node["target"] = json!({"adapter":{"kind":"audio_volume","voice":voice.raw()}});
        match case {
            0 => node["to"] = json!({"vec2": [0.0, 0.0]}),
            1 => node["to"] = json!({"float": -1.0}),
            2 => node["target"]["entity"] = json!(1_u64 << 32),
            3 => node["target"]["name"] = json!("ambiguous"),
            _ => node["target"]["adapter"]["voice"] = json!(u32::MAX),
        }
        let bytes = serde_json::to_vec(&data).unwrap();
        let mut id = acacia_tween_ffi::TweenIdFfi::default();
        let (status, error) = enter_world(&mut world, |_scope| {
            // SAFETY: the byte buffer and output storage remain valid for this call.
            let status = unsafe { acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id)) };
            (status, acacia_tween_last_error())
        })
        .unwrap();
        assert_ne!(status, StatusCode::Ok);
        assert_eq!(error, expected as u8);
        assert_eq!(id, acacia_tween_ffi::TweenIdFfi::default());
        assert_eq!(WorldTween::active_count(&world), 0);
    }
}
