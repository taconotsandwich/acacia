use super::*;
use crate::{AutomationCurve, AutomationPoint, FadeShape};

fn point(dsp_sample: u64, volume: f32) -> AutomationPoint {
    AutomationPoint {
        dsp_sample,
        value: volume,
        shape: FadeShape::Linear,
    }
}

#[test]
fn fade_curve_validation_editing_and_large_clock_precision() {
    let origin = u64::MAX - 100;
    let curve = AutomationCurve::new(&[point(origin, 0.0), point(origin + 10, 1.0)]).unwrap();
    assert_eq!(curve.value_at(origin - 1).unwrap_or(1.0), 0.0);
    assert_eq!(curve.value_at(origin + 5).unwrap_or(1.0), 0.5);
    assert_eq!(curve.value_at(u64::MAX).unwrap_or(1.0), 1.0);
    let curve = curve.with_point(point(origin + 5, 0.75)).unwrap();
    let curve = curve.with_point(point(origin + 5, 0.25)).unwrap();
    assert_eq!(curve.points().len(), 3);
    assert_eq!(curve.value_at(origin + 5).unwrap_or(1.0), 0.25);
    let curve = curve.without_points(origin..=origin + 5).unwrap();
    assert_eq!(curve.points(), &[point(origin + 10, 1.0)]);
    assert!(
        curve
            .without_points(std::ops::RangeInclusive::new(5, 4))
            .is_err()
    );
    assert!(AutomationCurve::new(&[point(2, 1.0), point(2, 0.0)]).is_err());
    assert!(AutomationCurve::new(&[point(2, 1.0), point(1, 0.0)]).is_err());
    for volume in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(AutomationCurve::new(&[point(0, volume)]).is_err());
    }
    assert_eq!(AutomationCurve::default().value_at(123).unwrap_or(1.0), 1.0);
    let points: Vec<_> = (0..AutomationCurve::MAX_POINTS as u64)
        .map(|sample| point(sample, 1.0))
        .collect();
    let curve = AutomationCurve::new(&points).unwrap();
    assert!(
        curve
            .with_point(point(AutomationCurve::MAX_POINTS as u64, 0.0))
            .is_err()
    );
    assert!(curve.with_point(point(1, 0.5)).is_ok());
}

#[test]
fn signed_automation_curves_interpolate_extremes_and_preserve_bounds_on_edits() {
    let curve = AutomationCurve::new(&[point(10, -24.0), point(30, 12.0)]).unwrap();
    assert_eq!(curve.value_at(0), Some(-24.0));
    assert_eq!(curve.value_at(20), Some(-6.0));
    assert_eq!(curve.value_at(40), Some(12.0));
    assert_eq!(curve.bounds(), Some((-24.0, 12.0)));
    let curve = curve.with_point(point(10, -12.0)).unwrap();
    assert_eq!(curve.bounds(), Some((-12.0, 12.0)));
    let curve = curve.without_points(10..=10).unwrap();
    assert_eq!(curve.bounds(), Some((12.0, 12.0)));
    let mut curve = curve.without_points(0..=u64::MAX).unwrap();
    assert_eq!(curve.value_at(20), None);
    assert_eq!(curve.bounds(), None);
    curve = curve.with_point(point(0, -1.0)).unwrap();
    curve.disable();
    assert_eq!(curve.value_at(20), None);
    assert_eq!(curve.bounds(), None);
    let curve = AutomationCurve::new(&[point(0, -f32::MAX), point(2, f32::MAX)]).unwrap();
    assert_eq!(curve.value_at(1), Some(0.0));
}

#[test]
fn signed_automation_cannot_replace_a_gain_curve_even_through_raw_commands() {
    let mut mixer = constant_voice(None);
    let curve = AutomationCurve::new(&[point(0, -1.0)]).unwrap();
    let voice = AudioCommand::SetVoiceFadePoints {
        voice_id: VoiceId(1),
        curve: curve.clone(),
    };
    let bus = AudioCommand::SetBusFadePoints {
        bus: BusId(0),
        curve,
    };
    let mut output = [0.0; 8];
    let operations = crate::test_allocation::measure_memory_operations(|| {
        mixer.apply_command(voice).unwrap();
        mixer.apply_command(bus).unwrap();
        mixer.render(&mut output, 8, 1, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(mixer.diagnostics().voices_rejected, 2);
    assert!(output.iter().all(|sample| *sample == 0.25));
}

fn constant_voice(start_at: Option<u64>) -> MixerEngine {
    let config = AudioConfig {
        buffer_size: 8,
        ..AudioConfig::default()
    };
    let mut mixer = MixerEngine::new_from_config(&config);
    mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from(vec![0.5; 1024]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                start_at,
                volume: 0.5,
                ..Default::default()
            },
        })
        .unwrap();
    mixer
}

#[test]
fn fade_point_shape_controls_the_outgoing_segment() {
    for (shape, expected) in [
        (FadeShape::Linear, 0.25),
        (FadeShape::EaseIn, 0.0625),
        (FadeShape::EaseOut, 0.4375),
        (FadeShape::SCurve, 0.15625),
    ] {
        let curve = AutomationCurve::new(&[
            AutomationPoint {
                shape,
                ..point(0, 0.0)
            },
            point(4, 1.0),
        ])
        .unwrap();
        assert_eq!(curve.value_at(1).unwrap_or(1.0), expected);
        assert_eq!(curve.value_at(4).unwrap_or(1.0), 1.0);
    }
}

#[test]
fn voice_and_bus_fade_points_are_sample_accurate_across_render_chunks() {
    let mut mixer = constant_voice(Some(3));
    mixer
        .apply_command(AudioCommand::SetVoiceFadePoints {
            voice_id: VoiceId(1),
            curve: AutomationCurve::new(&[point(3, 0.0), point(13, 1.0)]).unwrap(),
        })
        .unwrap();
    mixer
        .apply_command(AudioCommand::SetBusFadePoints {
            bus: BusId(0),
            curve: AutomationCurve::new(&[point(0, 0.5)]).unwrap(),
        })
        .unwrap();
    let output = render_mono(&mut mixer, 25);
    for (sample, value) in output.iter().enumerate() {
        let weight = ((sample as f32 - 3.0) / 10.0).clamp(0.0, 1.0);
        assert_close(*value, 0.125 * weight);
    }
    assert_eq!(mixer.active_voices.get(&VoiceId(1)).unwrap().volume, 0.5);
    assert_eq!(mixer.graph.buses[0].volume, 1.0);
}

#[test]
fn paused_voice_uses_current_clock_curve_on_resume() {
    let mut mixer = constant_voice(None);
    mixer
        .apply_command(AudioCommand::SetVoiceFadePoints {
            voice_id: VoiceId(1),
            curve: AutomationCurve::new(&[point(0, 0.0), point(20, 1.0)]).unwrap(),
        })
        .unwrap();
    render_mono(&mut mixer, 4);
    mixer
        .apply_command(AudioCommand::PauseVoice {
            voice_id: VoiceId(1),
        })
        .unwrap();
    assert!(render_mono(&mut mixer, 6).iter().all(|value| *value == 0.0));
    mixer
        .apply_command(AudioCommand::ResumeVoice {
            voice_id: VoiceId(1),
        })
        .unwrap();
    assert_close(render_mono(&mut mixer, 1)[0], 0.125);
    mixer.clock.set_paused(true);
    let position = mixer
        .active_voices
        .get(&VoiceId(1))
        .unwrap()
        .playback_position;
    assert!(
        render_mono(&mut mixer, 32)
            .iter()
            .all(|sample| *sample == 0.0)
    );
    assert_eq!(
        mixer
            .active_voices
            .get(&VoiceId(1))
            .unwrap()
            .playback_position,
        position
    );
    mixer.advance_clock(5);
    assert_eq!(mixer.clock.current_samples(), 11);
    mixer.clock.set_paused(false);
    assert_close(render_mono(&mut mixer, 1)[0], 0.25 * 11.0 / 20.0);
}

#[test]
fn clock_pause_keeps_scheduled_starts_and_stops_pending_across_large_callbacks() {
    let mut mixer = constant_voice(Some(8));
    mixer.clock.set_paused(true);
    assert!(
        render_mono(&mut mixer, 64)
            .iter()
            .all(|sample| *sample == 0.0)
    );
    assert_eq!(mixer.clock.current_samples(), 0);
    assert!(mixer.active_voices.get(&VoiceId(1)).is_none());
    mixer.clock.set_paused(false);
    let output = render_mono(&mut mixer, 12);
    assert!(output[..8].iter().all(|sample| *sample == 0.0));
    assert!(output[8..].iter().all(|sample| *sample > 0.0));
    mixer
        .apply_command(AudioCommand::StopVoiceAt {
            voice_id: VoiceId(1),
            dsp_sample: 16,
            fade: Fade::NONE,
        })
        .unwrap();
    mixer.clock.set_paused(true);
    assert!(
        render_mono(&mut mixer, 64)
            .iter()
            .all(|sample| *sample == 0.0)
    );
    assert!(mixer.active_voices.get(&VoiceId(1)).is_some());
    assert_eq!(mixer.clock.current_samples(), 12);
    mixer.clock.set_paused(false);
    let output = render_mono(&mut mixer, 8);
    assert!(output[..4].iter().all(|sample| *sample > 0.0));
    assert!(output[4..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn fade_curve_replace_render_and_reset_do_not_allocate_or_free() {
    let mut mixer = constant_voice(None);
    for bus in &mut mixer.graph.buses {
        bus.fade_points = AutomationCurve::new(&[point(0, 0.5)]).unwrap();
    }
    let voice = AudioCommand::SetVoiceFadePoints {
        voice_id: VoiceId(1),
        curve: AutomationCurve::new(&[point(0, 0.1), point(31, 0.9)]).unwrap(),
    };
    let bus = AudioCommand::SetBusFadePoints {
        bus: BusId(0),
        curve: AutomationCurve::new(&[point(0, 0.3)]).unwrap(),
    };
    let missing = AudioCommand::SetVoiceFadePoints {
        voice_id: VoiceId(999),
        curve: AutomationCurve::new(&[point(0, 0.4)]).unwrap(),
    };
    let mut output = [0.0; 32];
    let operations = crate::test_allocation::measure_memory_operations(|| {
        mixer.apply_command(voice).unwrap();
        mixer.apply_command(bus).unwrap();
        mixer.apply_command(missing).unwrap();
        mixer.render(&mut output, 32, 1, 48_000);
        mixer.reset_runtime_generation();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(
        mixer
            .graph
            .buses
            .iter()
            .all(|bus| bus.fade_points.value_at(32).unwrap_or(1.0) == 1.0)
    );
    assert!(mixer.drain_reclaims() >= 3);
}
