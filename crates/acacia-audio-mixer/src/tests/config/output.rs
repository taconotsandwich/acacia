use acacia_app::{AuthoringSettingsProvider, SettingsProvider};

use super::*;
use crate::AudioBackend;

#[test]
fn fallback_policy_round_trips_through_runtime_and_project_settings() {
    for &backend in AudioBackend::ALL {
        let config = AudioMixerSettings {
            output_backend: Some(AudioBackend::Phase),
            output_fallback_backend: Some(backend),
            ..Default::default()
        };
        assert_eq!(
            config,
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap()
        );
        assert_eq!(
            config,
            AudioMixerSettings::from_value_table(&config.to_value_table().unwrap()).unwrap()
        );
    }
}

#[test]
fn startup_and_recovery_only_change_backend_when_explicitly_configured() {
    let mut config = AudioMixerSettings {
        output_backend: Some(AudioBackend::Phase),
        output_device: Some("phase:default".into()),
        buffer_size: 128,
        ..Default::default()
    };
    for enabled in [false, true] {
        config.output_fallback_backend = enabled.then_some(AudioBackend::CoreAudio);
        let mut attempts = Vec::new();
        let output = config.select_output(|requested| {
            assert_eq!(requested.buffer_size, 128);
            assert_eq!(requested.sample_rate, 48_000);
            attempts.push((requested.output_backend, requested.output_device.clone()));
            if requested.output_backend == Some(AudioBackend::CoreAudio) {
                Ok(42)
            } else {
                Err("framework unavailable".into())
            }
        });
        let mut expected = vec![
            (Some(AudioBackend::Phase), Some("phase:default".into())),
            (Some(AudioBackend::Phase), None),
        ];
        if enabled {
            expected.push((Some(AudioBackend::CoreAudio), None));
            let (value, selected, original_error) = output.unwrap();
            assert_eq!(value, 42);
            assert_eq!(selected.output_backend, Some(AudioBackend::CoreAudio));
            assert!(selected.output_device.is_none());
            assert!(matches!(
                original_error,
                Some(OutputSelectionError::DefaultFailed { ref primary, ref default })
                    if primary.to_string() == "framework unavailable"
                        && default.to_string() == "framework unavailable"
            ));
        } else {
            let error = output.unwrap_err();
            assert!(matches!(
                error,
                OutputSelectionError::DefaultFailed { ref primary, ref default }
                    if primary.to_string() == "framework unavailable"
                        && default.to_string() == "framework unavailable"
            ));
        }
        assert_eq!(attempts, expected);
    }
}

#[test]
fn successful_outputs_and_invalid_selections_never_fall_back() {
    let config = AudioMixerSettings {
        output_backend: Some(AudioBackend::Phase),
        output_fallback_backend: Some(AudioBackend::CoreAudio),
        ..Default::default()
    };
    let mut attempts = 0;
    let (output, selected, error) = config
        .select_output(|_| {
            attempts += 1;
            Ok(42)
        })
        .unwrap();
    assert_eq!(attempts, 1);
    assert_eq!(output, 42);
    assert_eq!(selected, config);
    assert!(error.is_none());
    let config = AudioMixerSettings {
        output_device: Some("alsa:wrong-host".into()),
        ..config
    };
    attempts = 0;
    let error = config
        .select_output::<()>(|_| {
            attempts += 1;
            Err("wrong backend".into())
        })
        .unwrap_err();
    assert!(matches!(
        error,
        OutputSelectionError::Primary(ref primary) if primary.to_string() == "wrong backend"
    ));
    assert_eq!(attempts, 1);
}

#[test]
fn failed_fallback_reports_all_attempts_and_never_retries_the_same_backend() {
    let mut config = AudioMixerSettings {
        output_backend: Some(AudioBackend::Phase),
        output_fallback_backend: Some(AudioBackend::Phase),
        ..Default::default()
    };
    let mut attempts = 0;
    let error = config
        .select_output::<()>(|_| {
            attempts += 1;
            Err("unavailable".into())
        })
        .unwrap_err();
    assert!(matches!(
        error,
        OutputSelectionError::Primary(ref primary) if primary.to_string() == "unavailable"
    ));
    assert_eq!(attempts, 1);
    config.output_fallback_backend = Some(AudioBackend::CoreAudio);
    let error = config
        .select_output::<()>(|requested| Err(crate::engine::backend_id(requested.output_backend.unwrap()).into()))
        .unwrap_err();
    assert!(matches!(
        error,
        OutputSelectionError::FallbackFailed {
            ref primary,
            default: None,
            backend: AudioBackend::CoreAudio,
            ref fallback,
        } if primary.to_string() == "phase" && fallback.to_string() == "coreaudio"
    ));
    assert!(
        error.to_string().contains("phase") && error.to_string().contains("coreaudio"),
        "{error}"
    );
}

#[test]
fn implicit_platform_default_is_not_reopened_as_a_backend_fallback() {
    let backend = AudioBackend::from_host(cpal::default_host().id()).unwrap();
    for device in [None, Some(format!("{}:missing", crate::engine::backend_id(backend)))] {
        let expected_attempts = if device.is_some() { 2 } else { 1 };
        let config = AudioMixerSettings {
            output_device: device,
            output_fallback_backend: Some(backend),
            ..Default::default()
        };
        let mut attempts = 0;
        let error = config
            .select_output::<()>(|_| {
                attempts += 1;
                Err("device unavailable".into())
            })
            .unwrap_err();
        assert_eq!(attempts, expected_attempts);
        assert!(!matches!(error, OutputSelectionError::FallbackFailed { .. }), "{error}");
    }
}
