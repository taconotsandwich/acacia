use super::*;
use acacia_audio_clock::{AudioAutomationPoint, AudioAutomationTarget};
use acacia_audio_effects::CurveShape;

fn point(dsp_sample: u64, value: f32) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample,
        value,
        shape: CurveShape::Linear,
    }
}

#[test]
fn a_script_edits_a_curve_on_a_voice_and_on_a_bus() {
    let mut rig = Rig::new();
    let voice = rig.play();
    rig.ctx(|ctx| {
        for target in [
            AudioAutomationTarget::VoiceGain(voice.id()),
            AudioAutomationTarget::BusGain(AudioBusId::MASTER),
        ] {
            let curve = Audio::schedule_automation(ctx, target, &[point(100, 0.5), point(200, 1.0)]).unwrap();
            assert_eq!(curve.target(), target);
            curve.add_point(ctx, point(150, 0.75)).unwrap();
            assert_eq!(
                curve.points(ctx).unwrap(),
                [point(100, 0.5), point(150, 0.75), point(200, 1.0)]
            );
            assert!(matches!(
                curve.remove_points(ctx, 200, 100),
                Err(AudioError::InvalidParameter {
                    name: "automation points",
                    ..
                })
            ));
            curve.remove_points(ctx, 150, 200).unwrap();
            assert_eq!(curve.points(ctx).unwrap(), [point(100, 0.5)]);
            curve.replace_points(ctx, &[point(300, 0.25)]).unwrap();
            assert_eq!(curve.points(ctx).unwrap(), [point(300, 0.25)]);
            curve.cancel(ctx).unwrap();
            assert!(curve.points(ctx).is_err());
            assert!(curve.add_point(ctx, point(1, 1.0)).is_err());
        }
    });
}
