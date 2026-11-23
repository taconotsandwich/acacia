use acacia_audio::ffi::*;
use acacia_audio::{GraphPin, SourceGraphDefinition, SourceGraphNodeKind};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// Start the prepared graph `handle` with default play options, no
/// spatializer and no preset.
fn play(handle: u64, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play_source_graph(
            handle,
            None,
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
}

#[test]
fn graph_replacement_ffi_retains_released_programs_and_reports_completion() {
    let config = acacia_audio::AudioConfig {
        mix_layout: Some(acacia_audio::SpeakerLayout::mono()),
        command_queue_capacity: 16,
        ..Default::default()
    };
    let (mut world, rx) = super::support::audio_world_with_config(config.clone());
    rx.try_iter().for_each(drop);
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: Default::default(),
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    let bytes = definition.to_runtime_bytes().unwrap();
    let (mut old, mut new, mut voice) = (0, 0, 0);
    enter_world(&mut world, |_| {
        for out in [&mut old, &mut new] {
            // SAFETY: the graph bytes are live for their length and there are
            // no clip bindings.
            let status = unsafe {
                acacia_audio_source_graph_prepare(
                    super::support::runtime_memory().0,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    48_000,
                    0.0,
                    8,
                    std::ptr::null(),
                    0,
                    Out::from(out),
                )
            };
            assert_eq!(status, StatusCode::Ok);
        }
        assert_eq!(play(old, Out::from(&mut voice)), StatusCode::Ok);
        let mut state = 99;
        assert_eq!(
            acacia_audio_graph_replace(voice, u64::MAX, 3, 0.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_graph_replacement_state(voice, Out::from(&mut state)),
            StatusCode::Ok
        );
        assert_eq!(state, 0);
        assert_eq!(
            acacia_audio_graph_replace(voice, new, 3, 0.0, 0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_source_graph_release(old), StatusCode::Ok);
        assert_eq!(acacia_audio_source_graph_release(new), StatusCode::Ok);
        assert_eq!(
            acacia_audio_graph_replacement_state(voice, Out::from(&mut state)),
            StatusCode::Ok
        );
        assert_eq!(state, 1);
        #[cfg(feature = "test-support")]
        {
            let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
            while let Ok(command) = rx.try_recv() {
                mixer.apply_command(command).unwrap();
            }
            mixer.render(&mut [0.0; 8], 8, 1, 48_000);
            assert_eq!(
                acacia_audio_graph_replacement_state(voice, Out::from(&mut state)),
                StatusCode::Ok
            );
            assert_eq!(state, 3);
        }
        assert_eq!(
            acacia_audio_graph_replacement_state(voice, Out::null()),
            StatusCode::InvalidArgument
        );
        let (status, kept) = super::support::kept(99, |out| {
            acacia_audio_graph_replacement_state(u32::MAX, out)
        });
        assert_ne!(status, StatusCode::Ok);
        assert_eq!(kept, 99);
    })
    .expect("no world is bound");
}
