use super::*;
use crate::config::AudioConfigInternal;
use acacia_app::{AuthoringSettingsProvider, SettingsProvider};

#[test]
fn device_namespace_controls_host_selection_and_rejects_mismatch() {
    let default = cpal::default_host().id();
    let backend = AudioBackend::from_host(default).unwrap();
    let device = format!("{}:device:with:colons", crate::engine::backend_id(backend));
    assert_eq!(host_for(None, Some(&device)).unwrap().id(), default);
    assert_eq!(host_for(Some(backend), None).unwrap().id(), default);
    let other = AudioBackend::ALL
        .iter()
        .copied()
        .find(|value| *value != backend)
        .unwrap();
    assert!(matches!(
        host_for(Some(other), Some(&device)),
        Err(AudioBackendError::InvalidDevice(_))
    ));
    assert!(matches!(
        host_for(None, Some("unknown:device")),
        Err(AudioBackendError::InvalidDeviceId { .. })
    ));
    assert_eq!(crate::engine::backend_from_device_id("alsa:"), None);
    let unavailable = AudioBackend::ALL
        .iter()
        .copied()
        .find(|value| crate::engine::backend_host_id(*value).is_none())
        .unwrap();
    assert!(matches!(
        host_for(Some(unavailable), None),
        Err(AudioBackendError::NotCompiled(value)) if value == unavailable
    ));
}

#[test]
fn browser_ids_are_stripped_only_at_the_platform_boundary() {
    assert_eq!(browser_device("webaudio:default").unwrap(), "default");
    assert_eq!(browser_device("webaudio:opaque:123").unwrap(), "opaque:123");
    for invalid in ["", "default", "webaudio:", "coreaudio:default"] {
        assert!(browser_device(invalid).is_err());
    }
    assert!(validate_web_output(Some(AudioBackend::Wasapi), None).is_err());
    assert!(validate_web_output(None, Some("default")).is_err());
    assert!(validate_web_output(Some(AudioBackend::WebAudio), Some("webaudio:default")).is_ok());
}

#[test]
fn backend_configuration_round_trips_and_fallback_keeps_the_selected_host() {
    for &backend in AudioBackend::ALL {
        let config = crate::AudioMixerSettings {
            output_backend: Some(backend),
            output_device: Some(format!("{}:device", crate::engine::backend_id(backend))),
            ..Default::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        assert_eq!(
            serde_json::from_str::<crate::AudioMixerSettings>(&json).unwrap(),
            config
        );
        assert_eq!(
            crate::AudioMixerSettings::from_value_table(&config.to_value_table().unwrap()).unwrap(),
            config
        );
        let fallback = config.default_output_config();
        assert_eq!(fallback.output_backend, Some(backend));
        assert!(fallback.output_device.is_none());
        let inferred = crate::AudioMixerSettings {
            output_backend: None,
            ..config
        };
        assert_eq!(inferred.default_output_config().output_backend, Some(backend));
    }
    let config = crate::AudioMixerSettings {
        output_backend: Some(AudioBackend::Wasapi),
        output_device: Some("alsa:default".into()),
        ..Default::default()
    };
    assert!(config.validate().is_err());
    assert!(AudioBackend::try_from(255).is_err());
}

#[test]
fn inventory_reports_build_support_separately_from_host_availability() {
    let entries = crate::engine::audio_backends();
    assert_eq!(entries.len(), AudioBackend::ALL.len());
    assert_eq!(entries.iter().filter(|entry| entry.is_default).count(), 1);
    for entry in entries {
        let phase = cfg!(any(target_os = "macos", target_os = "ios")) && entry.backend == AudioBackend::Phase;
        assert_eq!(
            entry.compiled,
            crate::engine::backend_host_id(entry.backend).is_some() || phase
        );
        if phase {
            assert!(entry.output);
            assert!(!entry.input);
            assert!(!entry.is_default);
            assert!(!entry.server_controls_rate_and_buffer);
            assert!(!entry.external_port_routing);
        }
        assert!(!entry.available || entry.compiled);
        assert!(!entry.is_default || entry.compiled);
        assert!(!entry.input || entry.compiled);
        assert!(!entry.output || entry.compiled);
    }
}

#[test]
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn phase_capture_reports_its_output_only_capability() {
    for backend in [None, Some(AudioBackend::Phase)] {
        let error = host_for(backend, Some("phase:default")).err().unwrap();
        assert!(matches!(error, AudioBackendError::PhaseOutputOnly), "{error}");
    }
}
