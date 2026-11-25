use super::*;

#[test]
fn logical_defaults_are_present_for_both_directions() {
    let mut host = HostProbe {
        backend: acacia_audio_mixer::backend::AudioBackend::AAudio,
        devices: vec![probe("aaudio:2", None, Some(direction(2, 48_000)))],
        default_input: None,
        default_output: None,
    };
    host.include_default(
        AudioDeviceKind::Input,
        probe("aaudio:-1", Some(direction(1, 48_000)), None),
    );
    host.include_default(
        AudioDeviceKind::Output,
        probe("aaudio:-1", None, Some(direction(2, 48_000))),
    );
    let list = native::entries(host);
    assert_eq!(list.len(), 3);
    assert!(!list[0].is_default);
    assert_eq!(
        (
            list[1].id.as_str(),
            list[1].kind,
            list[1].channels,
            list[1].is_default
        ),
        ("aaudio:-1", AudioDeviceKind::Input, Some(1), true)
    );
    assert_eq!(
        (
            list[2].id.as_str(),
            list[2].kind,
            list[2].channels,
            list[2].is_default
        ),
        ("aaudio:-1", AudioDeviceKind::Output, Some(2), true)
    );
}

#[test]
fn a_listed_default_keeps_its_name_and_observed_format() {
    let mut host = HostProbe {
        backend: acacia_audio_mixer::backend::AudioBackend::AAudio,
        devices: vec![probe(
            "duplex",
            Some(direction(1, 44_100)),
            Some(direction(2, 48_000)),
        )],
        default_input: None,
        default_output: None,
    };
    let make_default = || DeviceProbe {
        id: "duplex".into(),
        name: "Generic default".into(),
        input: Some(direction(2, 48_000)),
        output: None,
    };
    host.include_default(AudioDeviceKind::Input, make_default());
    host.include_default(AudioDeviceKind::Output, make_default());
    let list = native::entries(host);
    assert_eq!(list.len(), 2);
    assert!(
        list.iter()
            .all(|device| device.is_default && device.name == "DUPLEX")
    );
    assert_eq!(
        (list[0].channels, list[0].sample_rate),
        (Some(1), Some(44_100))
    );
    assert_eq!(
        (list[1].channels, list[1].sample_rate),
        (Some(2), Some(48_000))
    );
}
