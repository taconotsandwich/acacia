use super::*;

fn clip_id() -> AssetId {
    AssetId::NIL
}

fn montage_id() -> AssetId {
    AssetId::NIL
}

fn test_montage(blend_in_dur: f32, blend_out_dur: f32) -> Montage {
    Montage {
        slot: "UpperBody".to_string(),
        sections: vec![
            MontageSection {
                name: "WindUp".to_string(),
                clip: (clip_id()).into(),
                clip_start: 0.0,
                clip_end: 1.0,
                next_section: Some("Strike".to_string()),
                speed: 1.0,
            },
            MontageSection {
                name: "Strike".to_string(),
                clip: (clip_id()).into(),
                clip_start: 1.0,
                clip_end: 2.0,
                next_section: Some("Recover".to_string()),
                speed: 1.0,
            },
            MontageSection {
                name: "Recover".to_string(),
                clip: (clip_id()).into(),
                clip_start: 2.0,
                clip_end: 3.0,
                next_section: None,
                speed: 1.0,
            },
        ],
        duration: 3.0,
        blend_in: BlendParams {
            duration: blend_in_dur,
            curve: BlendCurve::Linear,
        },
        blend_out: BlendParams {
            duration: blend_out_dur,
            curve: BlendCurve::Linear,
        },
        blend_out_trigger: 0.5,
        root_motion: false,
        tags: vec![],
    }
}

#[test]
fn test_montage_blend_in() {
    let montage = test_montage(0.5, 0.0);
    let handle = MontageHandle(1);
    let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

    assert_eq!(inst.phase, MontagePhase::BlendIn);
    assert_eq!(inst.blend_weight, 0.0);

    // Tick half the blend-in duration.
    inst.tick(0.25, &montage);
    assert_eq!(inst.phase, MontagePhase::BlendIn);
    assert!(
        (inst.blend_weight - 0.5).abs() < 1e-5,
        "weight={}",
        inst.blend_weight
    );

    // Tick the other half.
    inst.tick(0.25, &montage);
    assert_eq!(inst.phase, MontagePhase::Playing);
    assert!((inst.blend_weight - 1.0).abs() < 1e-5);
}

#[test]
fn test_montage_section_transition() {
    let montage = test_montage(0.0, 0.0);
    let handle = MontageHandle(2);
    let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

    assert_eq!(inst.phase, MontagePhase::Playing);
    assert_eq!(inst.current_section, 0);

    // Advance past the first section (clip_end = 1.0).
    inst.tick(1.1, &montage);
    assert_eq!(inst.current_section, 1, "should advance to Strike");
    assert!(
        (inst.cursor - 1.0).abs() < 1e-5,
        "cursor should reset to section clip_start"
    );

    // Advance past the second section.
    inst.tick(1.1, &montage);
    assert_eq!(inst.current_section, 2, "should advance to Recover");
}

#[test]
fn test_montage_combo_relink() {
    let montage = test_montage(0.0, 0.0);
    let handle = MontageHandle(3);
    let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

    // Default: WindUp -> Strike -> Recover.
    // Relink Strike to loop back to WindUp.
    inst.set_next_section(&montage, "Strike", "WindUp");

    // Advance through WindUp.
    inst.tick(1.1, &montage);
    assert_eq!(inst.current_section, 1); // Strike

    // Advance through Strike — should go to WindUp now, not Recover.
    inst.tick(1.1, &montage);
    assert_eq!(inst.current_section, 0, "should loop back to WindUp");
}

#[test]
fn test_montage_stop_blend_out() {
    let montage = test_montage(0.0, 0.4);
    let handle = MontageHandle(4);
    let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

    assert_eq!(inst.phase, MontagePhase::Playing);
    assert!((inst.blend_weight - 1.0).abs() < 1e-5);

    inst.stop();
    assert_eq!(inst.phase, MontagePhase::BlendOut);

    // Tick half the blend-out.
    inst.tick(0.2, &montage);
    assert_eq!(inst.phase, MontagePhase::BlendOut);
    assert!(
        (inst.blend_weight - 0.5).abs() < 1e-5,
        "weight={}, expected ~0.5",
        inst.blend_weight
    );

    // Tick the rest.
    inst.tick(0.2, &montage);
    assert_eq!(inst.phase, MontagePhase::Finished);
    assert!((inst.blend_weight - 0.0).abs() < 1e-5);
}

#[test]
fn test_blend_curve_evaluate() {
    // Linear
    assert!((BlendCurve::Linear.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((BlendCurve::Linear.evaluate(0.5) - 0.5).abs() < 1e-5);
    assert!((BlendCurve::Linear.evaluate(1.0) - 1.0).abs() < 1e-5);

    // EaseIn: t^2
    assert!((BlendCurve::EaseIn.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((BlendCurve::EaseIn.evaluate(0.5) - 0.25).abs() < 1e-5);
    assert!((BlendCurve::EaseIn.evaluate(1.0) - 1.0).abs() < 1e-5);

    // EaseOut: t*(2-t)
    assert!((BlendCurve::EaseOut.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((BlendCurve::EaseOut.evaluate(0.5) - 0.75).abs() < 1e-5);
    assert!((BlendCurve::EaseOut.evaluate(1.0) - 1.0).abs() < 1e-5);

    // EaseInOut
    assert!((BlendCurve::EaseInOut.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((BlendCurve::EaseInOut.evaluate(0.25) - 0.125).abs() < 1e-5);
    assert!((BlendCurve::EaseInOut.evaluate(0.5) - 0.5).abs() < 1e-5);
    assert!((BlendCurve::EaseInOut.evaluate(0.75) - 0.875).abs() < 1e-5);
    assert!((BlendCurve::EaseInOut.evaluate(1.0) - 1.0).abs() < 1e-5);

    // Clamping
    assert!((BlendCurve::Linear.evaluate(-1.0) - 0.0).abs() < 1e-5);
    assert!((BlendCurve::Linear.evaluate(2.0) - 1.0).abs() < 1e-5);
}
