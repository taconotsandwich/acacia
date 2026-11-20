use super::*;

#[test]
fn changes_keep_both_observations_and_distinguish_duplex_directions() {
    let mut devices = AudioDevices::new();
    let input = entry("duplex", AudioDeviceKind::Input, true);
    let output = entry("duplex", AudioDeviceKind::Output, false);
    devices.cache().store(vec![input.clone(), output.clone()]);
    let initial = devices.take_change().unwrap();
    assert_eq!(initial.previous_generation, 0);
    assert_eq!(initial.generation, 1);
    assert_eq!(initial.added().count(), 2);
    assert_eq!(
        initial
            .default_change(AudioDeviceKind::Input)
            .unwrap()
            .current,
        Some("duplex")
    );

    let mut renamed = input.clone();
    renamed.name = "USB microphone (ü)".into();
    renamed.sample_rate = Some(44_100);
    let speaker = entry("speakers", AudioDeviceKind::Output, true);
    devices
        .cache()
        .store(vec![renamed.clone(), speaker.clone()]);
    let changed = devices.take_change().unwrap();
    assert_eq!(changed.added().collect::<Vec<_>>(), [&speaker]);
    assert_eq!(changed.removed().collect::<Vec<_>>(), [&output]);
    let update = changed.updated().next().unwrap();
    assert_eq!(update.previous, &input);
    assert_eq!(update.current, &renamed);
    assert!(changed.default_change(AudioDeviceKind::Input).is_none());
    assert_eq!(
        changed
            .default_change(AudioDeviceKind::Output)
            .unwrap()
            .current,
        Some("speakers")
    );
    devices.cache().store(Vec::new());
    let lost = devices.take_change().unwrap();
    assert_eq!(
        lost.default_change(AudioDeviceKind::Input)
            .unwrap()
            .previous,
        Some("duplex")
    );
    assert_eq!(
        lost.default_change(AudioDeviceKind::Input).unwrap().current,
        None
    );
    assert_eq!(changed.current.as_ref(), &[renamed, speaker]);
    assert_eq!(initial.current.as_ref(), &[input, output]);
}

#[test]
fn rapid_device_changes_compare_the_last_delivered_and_final_lists() {
    let mut devices = AudioDevices::new();
    let old = entry("old", AudioDeviceKind::Output, true);
    let final_device = entry("final", AudioDeviceKind::Output, true);
    devices.cache().store(vec![old.clone()]);
    devices.take_change().unwrap();
    devices
        .cache()
        .store(vec![entry("temporary", AudioDeviceKind::Output, true)]);
    devices.cache().store(Vec::new());
    devices.cache().store(vec![final_device.clone()]);
    let change = devices.take_change().unwrap();
    assert_eq!((change.previous_generation, change.generation), (1, 4));
    assert_eq!(change.added().collect::<Vec<_>>(), [&final_device]);
    assert_eq!(change.removed().collect::<Vec<_>>(), [&old]);
    assert_eq!(
        change.default_change(AudioDeviceKind::Output).unwrap(),
        crate::AudioDefaultDeviceChange {
            previous: Some("old"),
            current: Some("final"),
        }
    );
    assert!(devices.take_change().is_none());
}
