use super::*;
use acacia_audio_effects::CurveShape;

#[test]
fn compensation_delays_clock_send_automation_with_its_audio() {
    for voice_send in [false, true] {
        for tap in [AudioSendTap::PreFader, AudioSendTap::PostFader] {
            let mut h = Harness::new();
            h.mixer.set_latency_compensation(8).unwrap();
            let voice = h.play(&[0.25; 32], 11, false);
            // The dry bus receives audio after five padding frames; its wet
            // route has three frames remaining. Voice sends run before padding.
            // Each curve uses the absolute clock at its own processing stage.
            let origin = if voice_send { 0 } else { 5 };
            let points = [
                AudioAutomationPoint {
                    dsp_sample: origin,
                    value: 0.0,
                    shape: CurveShape::Linear,
                },
                AudioAutomationPoint {
                    dsp_sample: origin + 16,
                    value: 1.0,
                    shape: CurveShape::Linear,
                },
            ];
            if voice_send {
                h.audio
                    .apply_preset(
                        voice,
                        &acacia_audio_voice::voice::preset::AudioPreset {
                            sends: vec![acacia_audio_voice::voice::routing::VoiceSend {
                                bus: AudioBusId::from_raw(29),
                                level: 1.0,
                                tap,
                            }],
                            ..Default::default()
                        },
                    )
                    .unwrap();
                h.audio
                    .schedule_automation(
                        AudioAutomationTarget::VoiceSend {
                            voice,
                            bus: AudioBusId::from_raw(29),
                            tap,
                        },
                        &points,
                    )
                    .unwrap();
            } else {
                h.mixer
                    .set_send(AudioBusId::from_raw(11), AudioBusId::from_raw(29), 1.0, tap)
                    .unwrap();
                h.mixer
                    .schedule_automation(
                        AudioAutomationTarget::BusSend {
                            source: AudioBusId::from_raw(11),
                            destination: AudioBusId::from_raw(29),
                            tap,
                        },
                        &points,
                    )
                    .unwrap();
            }
            let output = h.render::<48>();
            assert_eq!(output[..8], [0.0; 8]);
            for (frame, sample) in output[8..40].iter().enumerate() {
                let expected = 0.25 + 0.25 * (frame as f32 / 16.0).min(1.0);
                assert!(
                    (sample - expected).abs() < 1e-6,
                    "voice={voice_send} tap={tap:?} frame={frame}: {sample} != {expected}"
                );
            }
            assert!(output[40..].iter().all(|sample| sample.abs() < 1e-6));
        }
    }
}
