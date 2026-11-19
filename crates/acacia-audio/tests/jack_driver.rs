#![cfg(all(
    feature = "jack",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]

use acacia_audio::{AudioBackend, AudioDeviceKind, AudioDevices};
use cpal::traits::{DeviceTrait, HostTrait};

#[test]
#[ignore = "requires an isolated JACK server, or an explicitly absent server; fails on cpal 0.18.2, \
            whose JACK host always reports itself available and gives each JACK device both \
            input and output configs"]
fn jack_discovery_matches_server_availability_and_device_direction() {
    let available = match std::env::var("ACACIA_JACK_TEST_SERVER").as_deref() {
        Ok("present") => true,
        Ok("absent") => false,
        _ => panic!("set ACACIA_JACK_TEST_SERVER to present or absent"),
    };
    assert_eq!(
        cpal::available_hosts().contains(&cpal::HostId::Jack),
        available,
        "JACK availability must reflect whether a client can connect"
    );
    for _ in 0..3 {
        let host = cpal::host_from_id(cpal::HostId::Jack).unwrap();
        let devices: Vec<_> = host.devices().unwrap().collect();
        if !available {
            assert!(devices.is_empty());
            assert!(host.default_input_device().is_none());
            assert!(host.default_output_device().is_none());
            continue;
        }
        assert_eq!(devices.len(), 2);
        for device in devices {
            let id = device.id().unwrap().to_string();
            let input = id == "jack:input";
            assert!(input || id == "jack:output", "unstable JACK identity: {id}");
            assert_eq!(device.supports_input(), input);
            assert_eq!(device.supports_output(), !input);
            assert_eq!(
                device.supported_input_configs().unwrap().next().is_some(),
                input
            );
            assert_eq!(
                device.supported_output_configs().unwrap().next().is_some(),
                !input
            );
            assert_eq!(device.default_input_config().is_ok(), input);
            assert_eq!(device.default_output_config().is_ok(), !input);
            let default = if input {
                host.default_input_device()
            } else {
                host.default_output_device()
            };
            assert_eq!(default.unwrap().id().unwrap().to_string(), id);
        }
    }
    let backend = AudioBackend::enumerate()
        .into_iter()
        .find(|info| info.backend == AudioBackend::Jack)
        .unwrap();
    assert!(backend.compiled);
    assert!(backend.server_controls_rate_and_buffer);
    assert!(backend.shared_duplex_rate_and_buffer);
    assert!(backend.external_port_routing);
    assert_eq!(backend.available, available);
    let devices: Vec<_> = AudioDevices::enumerate()
        .unwrap()
        .into_iter()
        .filter(|device| device.backend == AudioBackend::Jack)
        .collect();
    assert_eq!(devices.len(), if available { 2 } else { 0 });
    for device in devices {
        assert_eq!(
            device.kind,
            if device.id == "jack:input" {
                AudioDeviceKind::Input
            } else {
                AudioDeviceKind::Output
            }
        );
        assert!(device.is_default);
        assert_eq!(device.channels, Some(2));
        assert!(device.sample_rate.is_some_and(|rate| rate > 0));
    }
}
