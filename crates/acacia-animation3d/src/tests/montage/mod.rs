use super::*;
use acacia_core::__private::playback::handle_from_raw;
use acacia_curve::Ease;

fn clip_id() -> AssetId {
    AssetId::NIL
}

fn montage_id() -> AssetId {
    AssetId::NIL
}

fn test_montage(blend_in_dur: f32, blend_out_dur: f32) -> Montage3D {
    Montage3D {
        slot: "UpperBody".to_string(),
        sections: vec![
            MontageSection3D {
                name: "WindUp".to_string(),
                clip: (clip_id()).into(),
                clip_start: 0.0,
                clip_end: 1.0,
                next_section: Some("Strike".to_string()),
                speed: 1.0,
                tags: Vec::new(),
            },
            MontageSection3D {
                name: "Strike".to_string(),
                clip: (clip_id()).into(),
                clip_start: 1.0,
                clip_end: 2.0,
                next_section: Some("Recover".to_string()),
                speed: 1.0,
                tags: Vec::new(),
            },
            MontageSection3D {
                name: "Recover".to_string(),
                clip: (clip_id()).into(),
                clip_start: 2.0,
                clip_end: 3.0,
                next_section: None,
                speed: 1.0,
                tags: Vec::new(),
            },
        ],
        duration: 3.0,
        blend_in: BlendParams {
            duration: blend_in_dur,
            curve: Ease::Linear,
        },
        blend_out: BlendParams {
            duration: blend_out_dur,
            curve: Ease::Linear,
        },
        blend_out_trigger: 0.5,
        root_motion: false,
        interruption: Default::default(),
    }
}

#[test]
fn test_montage_blend_in() {
    let montage = test_montage(0.5, 0.0);
    let handle = handle_from_raw(1);
    let mut inst = MontageInstance::new(&montage, handle, montage_id(), 1.0);

    assert_eq!(inst.phase, MontagePhase::BlendIn);
    assert_eq!(inst.blend_weight, 0.0);

    // Tick half the blend-in duration.
    inst.tick(0.25, &montage);
    assert_eq!(inst.phase, MontagePhase::BlendIn);
    assert!((inst.blend_weight - 0.5).abs() < 1e-5, "weight={}", inst.blend_weight);

    // Tick the other half.
    inst.tick(0.25, &montage);
    assert_eq!(inst.phase, MontagePhase::Playing);
    assert!((inst.blend_weight - 1.0).abs() < 1e-5);
}

#[test]
fn test_montage_section_transition() {
    let montage = test_montage(0.0, 0.0);
    let handle = handle_from_raw(2);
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
    let handle = handle_from_raw(3);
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
    let handle = handle_from_raw(4);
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
    assert!((Ease::Linear.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((Ease::Linear.evaluate(0.5) - 0.5).abs() < 1e-5);
    assert!((Ease::Linear.evaluate(1.0) - 1.0).abs() < 1e-5);

    // EaseIn: t^2
    assert!((Ease::InQuad.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((Ease::InQuad.evaluate(0.5) - 0.25).abs() < 1e-5);
    assert!((Ease::InQuad.evaluate(1.0) - 1.0).abs() < 1e-5);

    // EaseOut: t*(2-t)
    assert!((Ease::OutQuad.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((Ease::OutQuad.evaluate(0.5) - 0.75).abs() < 1e-5);
    assert!((Ease::OutQuad.evaluate(1.0) - 1.0).abs() < 1e-5);

    // EaseInOut
    assert!((Ease::InOutQuad.evaluate(0.0) - 0.0).abs() < 1e-5);
    assert!((Ease::InOutQuad.evaluate(0.25) - 0.125).abs() < 1e-5);
    assert!((Ease::InOutQuad.evaluate(0.5) - 0.5).abs() < 1e-5);
    assert!((Ease::InOutQuad.evaluate(0.75) - 0.875).abs() < 1e-5);
    assert!((Ease::InOutQuad.evaluate(1.0) - 1.0).abs() < 1e-5);

    // Clamping
    assert!((Ease::Linear.evaluate(-1.0) - 0.0).abs() < 1e-5);
    assert!((Ease::Linear.evaluate(2.0) - 1.0).abs() < 1e-5);
}

#[test]
fn a_section_ends_during_a_blend_in_that_outlasts_it() {
    let mut montage = test_montage(10.0, 0.0);
    montage.blend_out_trigger = 0.0;
    let mut inst = MontageInstance::new(&montage, handle_from_raw(1), montage_id(), 1.0);
    inst.tick(1.0, &montage);
    assert_eq!(inst.current_section, 1);
    assert_eq!(inst.phase, MontagePhase::BlendIn);
    inst.tick(1.0, &montage);
    inst.tick(1.0, &montage);
    assert!(inst.is_finished());
}

#[test]
fn stopping_during_a_blend_in_fades_from_the_current_weight() {
    let montage = test_montage(1.0, 1.0);
    let mut inst = MontageInstance::new(&montage, handle_from_raw(1), montage_id(), 1.0);
    inst.tick(0.25, &montage);
    assert!((inst.blend_weight - 0.25).abs() < 1e-5);
    inst.stop();
    inst.tick(0.5, &montage);
    assert!((inst.blend_weight - 0.125).abs() < 1e-5);
}

#[test]
fn stop_keeps_the_weight_it_started_from_across_a_second_stop() {
    let montage = test_montage(1.0, 1.0);
    let mut inst = MontageInstance::new(&montage, handle_from_raw(1), montage_id(), 1.0);
    inst.tick(0.5, &montage);
    inst.stop();
    inst.tick(0.5, &montage);
    inst.stop();
    inst.tick(0.25, &montage);
    assert!((inst.blend_weight - 0.125).abs() < 1e-5);
}

#[test]
fn reverse_playback_enters_at_section_ends_and_completes() {
    let mut montage = test_montage(0.0, 0.0);
    montage.sections[0].next_section = None;
    montage.sections[0].clip_end = 1.0;
    montage.blend_out_trigger = 0.0;
    let mut inst = MontageInstance::new(&montage, handle_from_raw(1), montage_id(), -1.0);
    inst.section_links = vec![None, None, None];
    assert_eq!(inst.cursor, 1.0);
    inst.tick(0.5, &montage);
    assert!((inst.cursor - 0.5).abs() < 1e-5);
    assert!(!inst.has_ended());
    inst.tick(0.5, &montage);
    assert!(inst.is_finished());
}

#[test]
fn reverse_playback_triggers_its_blend_out_near_the_start() {
    let mut montage = test_montage(0.0, 1.0);
    montage.blend_out_trigger = 0.25;
    let mut inst = MontageInstance::new(&montage, handle_from_raw(1), montage_id(), -1.0);
    inst.section_links = vec![None, None, None];
    inst.tick(0.5, &montage);
    assert_eq!(inst.phase, MontagePhase::Playing);
    inst.tick(0.3, &montage);
    assert_eq!(inst.phase, MontagePhase::BlendOut);
}

#[test]
fn a_fading_cursor_stays_inside_its_section() {
    let montage = test_montage(0.0, 5.0);
    let mut inst = MontageInstance::new(&montage, handle_from_raw(1), montage_id(), 1.0);
    inst.stop();
    inst.tick(3.0, &montage);
    assert_eq!(inst.cursor, 1.0);
    let mut reverse = MontageInstance::new(&montage, handle_from_raw(2), montage_id(), -1.0);
    reverse.stop();
    reverse.tick(3.0, &montage);
    assert_eq!(reverse.cursor, 0.0);
}

#[test]
fn section_requests_report_whether_the_section_exists() {
    let montage = test_montage(0.0, 0.0);
    let mut inst = MontageInstance::new(&montage, handle_from_raw(1), montage_id(), 1.0);
    assert!(inst.jump_to_section(&montage, "Strike"));
    assert_eq!(inst.cursor, 1.0);
    assert!(!inst.jump_to_section(&montage, "Missing"));
    assert_eq!(inst.current_section, 1);
    assert!(inst.set_next_section(&montage, "Recover", "WindUp"));
    assert!(!inst.set_next_section(&montage, "Recover", "Missing"));
    assert!(!inst.set_next_section(&montage, "Missing", "WindUp"));
}

#[test]
fn a_link_to_a_section_the_montage_lost_ends_it_in_both_directions() {
    let full = test_montage(0.0, 0.5);
    let mut shrunk = full.clone();
    shrunk.sections.truncate(1);
    for speed in [1.0, -1.0] {
        let mut inst = MontageInstance::new(&full, handle_from_raw(1), montage_id(), speed);
        assert_eq!(inst.tick(1.1, &shrunk), None);
        assert!(inst.is_finished());
        assert_eq!(inst.blend_weight, 0.0);
    }
}
