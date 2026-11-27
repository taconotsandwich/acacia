use acacia_audio::{AudioClip, AudioCommand, AudioConfig, AudioState, PlayOptions, VoiceId};
use acacia_ecs::World;
use acacia_scripting_core::abi::Out;
use acacia_tween::{TweenClip, TweenError, TweenTarget, runtime};

fn install(world: &mut World) -> (VoiceId, crossbeam_channel::Receiver<AudioCommand>) {
    let (tx, rx) = crossbeam_channel::bounded(4096);
    let mut state = AudioState::new(tx, &AudioConfig::default());
    let clip = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = state.play(&clip, &PlayOptions::default()).unwrap();
    world.insert_resource(state);
    (voice, rx)
}
#[test]
fn raw_bridge_rejects_incompatible_adapter_types_values_and_ambiguous_descriptors() {
    use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
    use acacia_tween_ffi::{acacia_tween_clip_play, acacia_tween_last_error};
    use serde_json::json;
    let mut world = World::new();
    let (voice, _rx) = install(&mut world);
    let named = TweenClip::to(
        TweenTarget::<f32>::named("voice").unwrap(),
        0.,
        1.,
        Default::default(),
    )
    .unwrap();
    let base: serde_json::Value = serde_json::from_slice(&named.serialize().unwrap()).unwrap();
    for (case, expected) in [
        (0, TweenError::TypeMismatch),
        (1, TweenError::InvalidValue),
        (2, TweenError::InvalidValue),
        (3, TweenError::InvalidComposition),
        (4, TweenError::MissingBinding),
    ] {
        let mut data = base.clone();
        let node = &mut data["nodes"][0];
        node["target"] = json!({"adapter":{"kind":"audio_volume","voice":voice.0}});
        match case {
            0 => node["value_kind"] = json!(1),
            1 => node["to"] = json!([-1., 0., 0., 0.]),
            2 => node["target"]["entity"] = json!(1_u64 << 32),
            3 => node["target"]["name"] = json!("ambiguous"),
            _ => node["target"]["adapter"]["voice"] = json!(u32::MAX),
        }
        let bytes = serde_json::to_vec(&data).unwrap();
        let mut id = acacia_tween_ffi::TweenIdFfi::default();
        let (status, error) = enter_world(&mut world, |_scope| {
            // SAFETY: the byte buffer and output storage remain valid for this call.
            let status = unsafe {
                acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id))
            };
            (status, acacia_tween_last_error())
        })
        .unwrap();
        assert_ne!(status, StatusCode::Ok);
        assert_eq!(error, expected as u8);
        assert_eq!(id, acacia_tween_ffi::TweenIdFfi::default());
        assert_eq!(runtime::active_count(&world), 0);
    }
}
