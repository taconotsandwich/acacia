use super::*;

#[test]
fn effective_device_format_and_stable_capture_format_cross_the_abi_separately() {
    let (mut world, writer, session) = capturing_world(2);
    writer
        .shared()
        .set_device_format(crate::input::DeviceFormat {
            id: "new:mic".into(),
            name: "Replacement microphone".into(),
            sample_rate: 24_000,
            channels: 1,
        });
    enter_world(&mut world, |_| {
        let mut format = idle_format();
        assert_eq!(
            acacia_audio_input_get_format(session, Out::from(&mut format)),
            1
        );
        assert_eq!(
            (format.device_sample_rate, format.device_channels),
            (24_000, 1)
        );
        assert_eq!(
            (format.capture_sample_rate, format.capture_channels),
            (RATE, 2)
        );
        assert_eq!((format.sample_rate, format.channels), (RATE, 2));
        assert_eq!(text(session, acacia_audio_input_get_device_id), "new:mic");
        assert_eq!(
            text(session, acacia_audio_input_get_device_name),
            "Replacement microphone"
        );
    })
    .expect("no world is bound");
}
