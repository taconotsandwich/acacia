use super::*;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::backend::AudioBackend;

#[test]
fn a_failed_host_keeps_its_cache_while_other_hosts_refresh() {
    let previous = vec![entry("coreaudio:old", AudioDeviceKind::Output, true)];
    let probe = HostProbe {
        backend: AudioBackend::Alsa,
        devices: vec![probe("alsa:default", None, Some(direction(2, 48_000)))],
        default_input: None,
        default_output: Some("alsa:default".into()),
    };
    let list = native::merge_probes(
        vec![
            (
                AudioBackend::CoreAudio,
                Err(AudioError::Device("transient error".into())),
            ),
            (AudioBackend::Alsa, Ok(probe)),
        ],
        &previous,
    )
    .unwrap();
    assert_eq!(list[0], previous[0]);
    assert_eq!(list[1].backend, AudioBackend::Alsa);
    assert!(list[1].is_default);
    let list = native::merge_probes(
        vec![(
            AudioBackend::CoreAudio,
            Ok(HostProbe {
                backend: AudioBackend::CoreAudio,
                devices: vec![],
                default_input: None,
                default_output: None,
            }),
        )],
        &previous,
    )
    .unwrap();
    assert!(list.is_empty());
    assert!(
        native::merge_probes(
            vec![(
                AudioBackend::CoreAudio,
                Err(AudioError::Device("discovery failed".into()))
            ),],
            &previous
        )
        .is_err()
    );
}
