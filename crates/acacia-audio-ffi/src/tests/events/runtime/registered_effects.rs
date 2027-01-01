use super::definition;
use crate::device::effects::parameters::param;
use crate::events::event::acacia_audio_event_get_effect_param;
use crate::events::event::acacia_audio_event_get_effect_param_bool;
use crate::events::event::acacia_audio_event_get_effect_param_count;
use crate::events::event::acacia_audio_event_get_effect_param_data;
use crate::events::event::acacia_audio_event_get_effect_param_info;
use crate::events::event::acacia_audio_event_get_effect_param_int;
use crate::events::event::acacia_audio_event_get_effect_param_name;
use crate::events::event::acacia_audio_event_release;
use crate::events::event::acacia_audio_event_set_effect_param_bool;
use crate::events::event::acacia_audio_event_set_effect_param_data;
use crate::events::event::acacia_audio_event_set_effect_param_int;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::AudioState;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::processor::registry::AudioProcessorId;
use acacia_audio_voice::voice::preset::AudioEffectPreset;
use acacia_audio_voice::voice::preset::EffectDefinition;
use acacia_benchmark_support::audio_processor_fixture as test_fixture;
use std::sync::Arc;

fn registered(audio: &AudioState) -> (AudioProcessorId, Arc<test_fixture::Counters>) {
    let counters = Arc::new(test_fixture::Counters::default());
    let parameters = test_fixture::parameters();
    let descriptor = test_fixture::descriptor(&counters, &parameters);
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe {
        audio
            .processors()
            .unwrap()
            .lock()
            .register_effect("event gain", &descriptor, &audio.memory())
    }
    .unwrap();
    (id, counters)
}

fn event() -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.effects = vec![AudioEffectPreset {
        effect: EffectDefinition::Registered {
            processor: "event gain".into(),
        },
        parameters: Vec::new(),
        bypass: false,
    }];
    definition
}

#[test]
fn typed_event_ffi_copies_data_and_preserves_destinations_on_rejection() {
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(sender, &AudioMixerSettings::default());
    let (_, _counts) = registered(&audio);
    let mut events = AudioEvents::new(&audio, 8, 1).unwrap();
    let id = events.create(Arc::new(event())).unwrap().raw();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(events);
    enter_world(&mut world, |_| typed_event_ffi(id)).expect("no world is bound");
}

/// Drives the typed event exports inside the bound world.
fn typed_event_ffi(id: u32) {
    use crate::ffi_types::FfiAudioEffectParameterInfo;
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::StatusCode;
    assert_eq!(acacia_audio_event_get_effect_param_count(id, 0), 4);
    assert_eq!(acacia_audio_event_get_effect_param_count(id, 8), -1);
    let mut descriptor = std::mem::MaybeUninit::<FfiAudioEffectParameterInfo>::uninit();
    assert_eq!(
        acacia_audio_event_get_effect_param_info(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            Out::from(&mut descriptor)
        ),
        StatusCode::Ok
    );
    // SAFETY: the export returned `Ok`, so it wrote the descriptor.
    assert_eq!(unsafe { descriptor.assume_init() }.shape, 1);
    assert_eq!(
        acacia_audio_event_get_effect_param_info(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            Out::null()
        ),
        StatusCode::InvalidArgument
    );
    let mut text = [99; 8];
    // SAFETY: `text` is writable for the capacity passed with it.
    let required = unsafe {
        acacia_audio_event_get_effect_param_name(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            text.as_mut_ptr(),
            4,
        )
    };
    assert_eq!(required, 5);
    assert_eq!(text, [99; 8]);
    // SAFETY: `text` is writable for the capacity passed with it.
    let required = unsafe {
        acacia_audio_event_get_effect_param_name(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            text.as_mut_ptr(),
            8,
        )
    };
    assert_eq!(required, 5);
    assert_eq!(&text[..5], b"steps");
    let mut integer = 99;
    assert_eq!(
        acacia_audio_event_set_effect_param_int(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            3
        ),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_event_get_effect_param_int(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            Out::from(&mut integer)
        ),
        StatusCode::Ok
    );
    assert_eq!(integer, 3);
    assert_eq!(
        acacia_audio_event_get_effect_param_int(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 0),
            Out::from(&mut integer)
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(integer, 3);
    assert!(
        acacia_audio_event_get_effect_param(id, 0, param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1))
            .is_nan()
    );
    let mut boolean = 99;
    assert_eq!(
        acacia_audio_event_set_effect_param_bool(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 2),
            0
        ),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_event_set_effect_param_bool(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 2),
            2
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_event_get_effect_param_bool(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 2),
            Out::from(&mut boolean)
        ),
        StatusCode::Ok
    );
    assert_eq!(boolean, 0);
    assert_eq!(
        acacia_audio_event_get_effect_param_bool(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            Out::from(&mut boolean)
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(boolean, 0);
    let mut payload = [2, 7];
    // SAFETY: `payload` is readable for the length passed with it.
    let status = unsafe {
        acacia_audio_event_set_effect_param_data(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
            payload.as_ptr(),
            2,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    payload.fill(0);
    for (pointer, length) in [
        (std::ptr::null(), 1),
        (payload.as_ptr(), -1),
        (std::ptr::null(), 65_537),
    ] {
        // SAFETY: each pair is rejected before the pointer is read.
        let status = unsafe {
            acacia_audio_event_set_effect_param_data(
                id,
                0,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                pointer,
                length,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }
    let mut output = [99; 4];
    // SAFETY: a zero capacity queries the length without writing.
    let required = unsafe {
        acacia_audio_event_get_effect_param_data(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
            0,
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(required, 2);
    for (default, capacity, required, expected) in
        [(0, 1, 2, [99; 4]), (0, 4, 2, [2, 7, 99, 99]), (1, 4, 1, [1, 7, 99, 99])]
    {
        // SAFETY: `output` is writable for the capacity passed with it.
        let length = unsafe {
            acacia_audio_event_get_effect_param_data(
                id,
                0,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                default,
                output.as_mut_ptr(),
                capacity,
            )
        };
        assert_eq!(length, required);
        assert_eq!(output, expected);
    }
    for (index, default, capacity) in [(0, 0, 4), (3, 2, 4), (3, 0, -1)] {
        // SAFETY: `output` is writable for every non-negative capacity
        // passed with it; the negative one is rejected before any write.
        let length = unsafe {
            acacia_audio_event_get_effect_param_data(
                id,
                0,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, index),
                default,
                output.as_mut_ptr(),
                capacity,
            )
        };
        assert_eq!(length, -1);
        assert_eq!(output, [1, 7, 99, 99]);
    }
    // SAFETY: an empty payload is not read.
    let status = unsafe {
        acacia_audio_event_set_effect_param_data(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: `output` is writable for the capacity passed with it.
    let length = unsafe {
        acacia_audio_event_get_effect_param_data(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
            0,
            output.as_mut_ptr(),
            4,
        )
    };
    assert_eq!(length, 0);
    assert_eq!(output, [1, 7, 99, 99]);
    assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
    assert_eq!(
        acacia_audio_event_get_effect_param_int(
            id,
            0,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            Out::from(&mut integer)
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(integer, 3);
}
