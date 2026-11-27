use acacia_audio::{GraphPin, GraphSignal, GraphValue, SourceGraphDefinition, SourceGraphNodeKind};
use acacia_audio_ffi::ffi_types::{FfiAudioGraphClip, FfiAudioMemoryUsage};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::{loaded_asset, release_asset_handle};
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{kept, written};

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

/// Prepare an oscillator-only program from `bytes` under `memory`.
fn prepare(memory: u64, bytes: &[u8], out: Out<'_, u64>) -> StatusCode {
    // SAFETY: the graph bytes are live for the length passed with them and
    // there are no clip bindings.
    unsafe {
        acacia_audio_source_graph_prepare(
            memory,
            bytes.as_ptr(),
            bytes.len() as u32,
            48_000,
            0.0,
            8,
            std::ptr::null(),
            0,
            out,
        )
    }
}

fn dsp_usage(memory: u64) -> FfiAudioMemoryUsage {
    let blank = FfiAudioMemoryUsage {
        limit_bytes: 0,
        reserved_bytes: 0,
        peak_bytes: 0,
        rejected_allocations: 0,
    };
    let (status, usage) = kept(blank, |out| acacia_audio_memory_usage(memory, 4, out));
    assert_eq!(status, StatusCode::Ok);
    usage
}

#[test]
fn program_memory_ffi_admits_without_world_and_rejects_released_owners() {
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
    let memory = written(|out| acacia_audio_memory_create(out)).unwrap();
    assert_eq!(
        kept(99, |out| prepare(u64::MAX, &bytes, out)),
        (StatusCode::InvalidArgument, 99)
    );
    assert_eq!(acacia_audio_set_memory_limit(memory, 4, 0), StatusCode::Ok);
    assert_eq!(
        kept(99, |out| prepare(memory, &bytes, out)),
        (StatusCode::PoolFull, 99)
    );
    assert_eq!(dsp_usage(memory).reserved_bytes, 0);
    assert_eq!(
        acacia_audio_set_memory_limit(memory, 4, u64::MAX),
        StatusCode::Ok
    );
    let program = written(|out| prepare(memory, &bytes, out)).unwrap();
    let usage = dsp_usage(memory);
    assert!(usage.peak_bytes > usage.reserved_bytes && usage.reserved_bytes > 0);
    assert_eq!(acacia_audio_source_graph_release(program), StatusCode::Ok);
    assert_eq!(dsp_usage(memory).reserved_bytes, 0);
    let program = written(|out| prepare(memory, &bytes, out)).unwrap();
    assert_eq!(acacia_audio_memory_release(memory), StatusCode::Ok);
    assert_eq!(
        kept(99, |out| prepare(memory, &bytes, out)),
        (StatusCode::InvalidArgument, 99)
    );
    assert_eq!(acacia_audio_source_graph_release(program), StatusCode::Ok);
}

#[test]
fn source_graph_ffi_accepts_streamed_assets_and_retriggers_without_source_files() {
    use acacia_audio::{AudioClip, AudioCodec};
    use acacia_core::AssetId;
    use acacia_loader::{Handle, UntypedHandle};
    use acacia_scripting_core::assets::alloc_asset_handle;
    let config = acacia_audio::AudioConfig {
        mix_layout: Some(acacia_audio::SpeakerLayout::mono()),
        command_queue_capacity: 16,
        ..Default::default()
    };
    let (mut world, rx) = super::support::audio_world_with_config(config.clone());
    rx.try_iter().for_each(drop);
    let asset = Handle::<AudioClip>::new(AssetId::new());
    asset.set_loading();
    let mut encoded = super::support::generate_pcm16_wav_bytes(48_000, 1, 100_000);
    for sample in encoded[44..].as_chunks_mut::<2>().0 {
        sample.copy_from_slice(&8192i16.to_le_bytes());
    }
    asset.set_loaded(AudioClip::streaming_encoded(
        "missing-graph-source.wav".into(),
        AudioCodec::Wav,
        encoded.into(),
        48_000,
        1,
        100_000,
        100_000.0 / 48_000.0,
    ));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&asset));
    drop(asset);
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "stream".into(),
                channels: 1,
                looping: false,
                autoplay: false,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "play".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .connect(GraphPin::new(2, "out"), GraphPin::new(1, "play"))
        .output("audio", GraphPin::new(1, "audio"));
    let bytes = definition.to_runtime_bytes().unwrap();
    let binding = FfiAudioGraphClip {
        key: b"stream".as_ptr(),
        key_length: 6,
        handle,
    };
    let (mut program, mut voice) = (0, 0);
    let prepared = enter_world(&mut world, |_| {
        // SAFETY: the graph bytes and the binding are live for the lengths
        // passed with them, and the binding's key is a live 6-byte string.
        let status = unsafe {
            acacia_audio_source_graph_prepare(
                super::support::runtime_memory().0,
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                0.0,
                8,
                &binding,
                1,
                Out::from(&mut program),
            )
        };
        release_asset_handle(handle).unwrap();
        if !cfg!(feature = "wav") {
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(program, 0);
            return false;
        }
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(play(program, Out::from(&mut voice)), StatusCode::Ok);
        assert_eq!(acacia_audio_source_graph_release(program), StatusCode::Ok);
        // SAFETY: the input name is a live 4-byte string.
        unsafe {
            assert_eq!(
                acacia_audio_graph_trigger(voice, b"play".as_ptr(), 4, 3),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_graph_trigger(voice, b"play".as_ptr(), 4, 8),
                StatusCode::Ok
            );
        }
        true
    })
    .expect("no world is bound");
    if !prepared {
        return;
    }
    let command = rx.recv().unwrap();
    #[cfg(feature = "test-support")]
    {
        let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
        mixer.apply_command(command).unwrap();
        let mut output = [0.0; 32];
        mixer.render(&mut output, 32, 1, 48_000);
        assert_eq!(&output[..3], &[0.0; 3]);
        assert!(
            output[3..]
                .iter()
                .all(|sample| (*sample - 0.25).abs() < 1e-6)
        );
    }
    #[cfg(not(feature = "test-support"))]
    drop(command);
}

#[test]
fn graph_program_ffi_owns_assets_and_checks_control_types_and_capacity() {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: true,
                autoplay: false,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "play".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Input {
                name: "gain".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            4,
            SourceGraphNodeKind::Gain {
                channels: 1,
                gain: 1.0,
            },
        )
        .node(
            5,
            SourceGraphNodeKind::Input {
                name: "integer".into(),
                signal: GraphSignal::Integer,
                default: None,
            },
        )
        .node(
            6,
            SourceGraphNodeKind::Input {
                name: "boolean".into(),
                signal: GraphSignal::Boolean,
                default: None,
            },
        )
        .connect(GraphPin::new(2, "out"), GraphPin::new(1, "play"))
        .connect(GraphPin::new(1, "audio"), GraphPin::new(4, "audio"))
        .connect(GraphPin::new(3, "out"), GraphPin::new(4, "gain"))
        .output("audio", GraphPin::new(4, "audio"));
    let bytes = definition.to_runtime_bytes().unwrap();
    let config = acacia_audio::AudioConfig {
        mix_layout: Some(acacia_audio::SpeakerLayout::mono()),
        command_queue_capacity: 8,
        ..Default::default()
    };
    let (mut world, rx) = super::support::audio_world_with_config(config.clone());
    rx.try_iter().for_each(drop);
    let (mut id, mut clip, mut graph, mut voice) = ([0; 16], 0, 0, 0);
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_clip_generated(
                0,
                440.0,
                0.01,
                48_000,
                Out::from(&mut id),
                Out::from(&mut clip)
            ),
            StatusCode::Ok
        );
        let binding = FfiAudioGraphClip {
            key: b"tone".as_ptr(),
            key_length: 4,
            handle: clip,
        };
        // SAFETY: the graph bytes and the binding are live for the lengths
        // passed with them, and the binding's key is a live 4-byte string.
        let prepared = unsafe {
            acacia_audio_source_graph_prepare(
                super::support::runtime_memory().0,
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                0.0,
                4,
                &binding,
                1,
                Out::from(&mut graph),
            )
        };
        assert_eq!(prepared, StatusCode::Ok);
        release_asset_handle(clip).unwrap();
        assert_eq!(play(graph, Out::from(&mut voice)), StatusCode::Ok);
        assert_eq!(acacia_audio_source_graph_release(graph), StatusCode::Ok);
        assert_eq!(
            acacia_audio_source_graph_release(graph),
            StatusCode::InvalidArgument
        );
        // SAFETY: every input name is a live byte string of the length passed
        // with it; the null name with a nonzero length is a rejection under
        // test.
        unsafe {
            assert_eq!(
                acacia_audio_graph_set_integer(voice, b"gain".as_ptr(), 4, 1, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_graph_set_float(voice, b"gain".as_ptr(), 4, f32::NAN, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_graph_set_boolean(voice, b"boolean".as_ptr(), 7, 2, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_graph_trigger(voice, b"gain".as_ptr(), 4, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_graph_trigger(voice, std::ptr::null(), 4, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_graph_trigger(voice, b"play".as_ptr(), 4, 5),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_graph_set_float(voice, b"gain".as_ptr(), 4, 0.5, 8),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_graph_set_integer(voice, b"integer".as_ptr(), 7, i32::MAX, 0),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_graph_set_boolean(voice, b"boolean".as_ptr(), 7, 1, 0),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_graph_trigger(voice, b"play".as_ptr(), 4, 10),
                StatusCode::PoolFull
            );
        }
        let start = rx.recv().unwrap();
        #[cfg(feature = "test-support")]
        {
            let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
            mixer.apply_command(start).unwrap();
            let mut output = [0.0; 32];
            mixer.render(&mut output, 32, 1, 48_000);
            assert_eq!(&output[..5], &[0.0; 5]);
            assert!(output[6..].iter().any(|v| v.abs() > 0.01));
            // SAFETY: the input name is a live 4-byte string.
            let triggered = unsafe { acacia_audio_graph_trigger(voice, b"play".as_ptr(), 4, 33) };
            assert_eq!(triggered, StatusCode::Ok);
        }
        #[cfg(not(feature = "test-support"))]
        drop(start);
        assert_eq!(
            kept(99, |out| play(graph, out)),
            (StatusCode::InvalidArgument, 99)
        );
    });
}

#[test]
fn graph_ffi_validates_assets_and_does_not_partially_write_on_failure() {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            45,
            SourceGraphNodeKind::Clip {
                clip: "clip".into(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(45, "audio"));
    let bytes = graph.to_runtime_bytes().unwrap();
    let expected = acacia_binary::binary_value::encode(
        &acacia_binary::to_value(graph.validate(None).unwrap()).unwrap(),
    )
    .unwrap();
    let mut order = vec![99; expected.len() + 1];
    let (mut id, mut clip, mut handle) = ([0; 16], 0, 0);
    // SAFETY: every graph, binding, key and output pointer comes from a live
    // buffer of the length passed with it; the null pointers paired with
    // nonzero lengths are the rejections under test.
    unsafe {
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                0,
                std::ptr::null(),
                0,
                order.as_mut_ptr(),
                0
            ),
            expected.len() as i32
        );
        assert!(order.iter().all(|&byte| byte == 99));
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                std::ptr::null(),
                0,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
        assert!(order.iter().all(|&byte| byte == 99));
        assert_eq!(
            acacia_audio_clip_generated(
                0,
                440.0,
                0.01,
                48_000,
                Out::from(&mut id),
                Out::from(&mut clip)
            ),
            StatusCode::Ok
        );
        let binding = FfiAudioGraphClip {
            key: b"clip".as_ptr(),
            key_length: 4,
            handle: clip,
        };
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                &binding,
                1,
                order.as_mut_ptr(),
                order.len() as u32
            ),
            expected.len() as i32
        );
        assert_eq!(&order[..expected.len()], expected);
        assert_eq!(order[expected.len()], 99);
        assert_eq!(
            acacia_audio_source_graph_create(
                bytes.as_ptr(),
                bytes.len() as u32,
                Out::from(&mut id),
                Out::from(&mut handle)
            ),
            StatusCode::Ok
        );
        assert_eq!(
            *loaded_asset::<SourceGraphDefinition>(handle).unwrap(),
            graph
        );
        let count = acacia_audio_source_graph_read(handle, std::ptr::null_mut(), 0);
        assert_eq!(count, bytes.len() as i32);
        let mut read = vec![0; count as usize];
        assert_eq!(
            acacia_audio_source_graph_read(handle, read.as_mut_ptr(), count as u32),
            count
        );
        assert_eq!(
            SourceGraphDefinition::from_runtime_bytes(&read).unwrap(),
            graph
        );
        assert_eq!(
            acacia_audio_source_graph_read(clip, read.as_mut_ptr(), count as u32),
            -1
        );
        assert_eq!(
            acacia_audio_source_graph_validate(
                std::ptr::null(),
                1,
                0,
                std::ptr::null(),
                0,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                std::ptr::null(),
                1,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
        let duplicates = [binding, binding];
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                duplicates.as_ptr(),
                2,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
    }
    release_asset_handle(clip).unwrap();
    release_asset_handle(handle).unwrap();
    // SAFETY: a null output with zero capacity is a size query.
    unsafe {
        assert_eq!(
            acacia_audio_source_graph_read(handle, std::ptr::null_mut(), 0),
            -1
        );
    }
}
