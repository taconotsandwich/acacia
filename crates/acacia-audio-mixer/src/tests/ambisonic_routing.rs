use super::*;
use acacia_audio_spatial::AudioListener;
use acacia_audio_spatial::AudioListenerBlend;
use acacia_audio_spatial::ListenerState;
use acacia_audio_spatial::{AudioAmbisonicOptions, AudioAmbisonicSpace};

fn routing(
    options: AudioAmbisonicOptions,
    listeners: ListenerSet,
    selection: AudioListenerSelection,
    input: [f32; 4],
) -> [f32; 2] {
    let mut prepared = PreparedAmbisonic::new(
        options,
        &AudioSpeakerLayout::stereo(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut output = [0.0; 2];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        prepared.configure(&listeners, selection, None);
        prepared.matrix().process(&input, &mut output).unwrap();
        prepared.filter(&mut output, 2, 48_000, None);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    output
}

fn close(actual: [f32; 2], expected: [f32; 2]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
    }
}

#[test]
fn soundfield_source_and_listener_rotations_use_acacia_world_axes() {
    let options = AudioAmbisonicOptions::default();
    close(
        routing(
            options,
            ListenerSet::default(),
            Default::default(),
            [1.0, 1.0, 0.0, 0.0],
        ),
        [1.0, 0.0],
    );
    close(
        routing(
            AudioAmbisonicOptions {
                rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                ..options
            },
            ListenerSet::default(),
            Default::default(),
            [1.0, 0.0, 0.0, 1.0],
        ),
        [1.0, 0.0],
    );
    let mut listeners = ListenerSet::default();
    listeners
        .set(
            0,
            Some(AudioListener {
                state: ListenerState {
                    forward: Vec3::X,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    close(
        routing(options, listeners, Default::default(), [1.0, 0.0, 0.0, 1.0]),
        [0.0, 1.0],
    );
    close(
        routing(
            AudioAmbisonicOptions {
                space: AudioAmbisonicSpace::Listener,
                ..options
            },
            listeners,
            Default::default(),
            [1.0, 0.0, 0.0, 1.0],
        ),
        [0.5, 0.5],
    );
}

#[test]
fn soundfield_listener_blending_uses_weights_volumes_and_empty_masks() {
    let mut listeners = ListenerSet::default();
    listeners
        .set(
            1,
            Some(AudioListener {
                state: ListenerState {
                    forward: Vec3::X,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    let selection = AudioListenerSelection {
        mask: 3,
        blend: AudioListenerBlend::Weighted,
    };
    close(
        routing(Default::default(), listeners, selection, [1.0, 0.0, 0.0, 1.0]),
        [0.25, 0.75],
    );
    let mut second = *listeners.get(1).unwrap();
    second.weight = 3.0;
    second.volume = 0.5;
    listeners.set(1, Some(second)).unwrap();
    close(
        routing(Default::default(), listeners, selection, [1.0, 0.0, 0.0, 1.0]),
        [0.125, 0.5],
    );
    close(
        routing(
            Default::default(),
            listeners,
            AudioListenerSelection { mask: 0, ..selection },
            [1.0, 0.0, 0.0, 1.0],
        ),
        [0.0, 0.0],
    );
}

#[test]
fn soundfield_paths_filter_only_for_a_selected_listener_with_occlusion() {
    let mut params = [None; acacia_audio_spatial::MAX_LISTENERS];
    params[1] = Some(acacia_audio_spatial::AudioOcclusion {
        occlusion: 0.5,
        obstruction: 0.0,
    });
    let mut paths = paths::SoundfieldPaths::new().unwrap();
    paths.configure(&params, 48_000);
    paths.select(0b01);
    assert!(!paths.enabled);
    paths.select(0b10);
    assert!(paths.enabled);
}
