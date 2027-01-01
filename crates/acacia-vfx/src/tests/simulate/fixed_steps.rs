// ---------------------------------------------------------------------------
// Prewarm and seek run whole fixed steps, then the rest
// ---------------------------------------------------------------------------

#[test]
fn a_seek_runs_whole_steps_then_one_for_the_rest() {
    let steps: Vec<f32> = fixed_steps(0.05).collect();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0], PREWARM_STEP);
    assert!((steps[1] - (0.05 - PREWARM_STEP)).abs() < 1e-6, "{steps:?}");
    assert_eq!(
        fixed_steps(0.1).collect::<Vec<_>>(),
        vec![PREWARM_STEP; 3],
        "a whole number of steps leaves no remainder"
    );
    for nothing in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(fixed_steps(nothing).count(), 0, "{nothing}");
    }
}

#[test]
fn a_huge_seek_is_cut_short() {
    use crate::test_support::logged;
    let cut_warnings = |logs: &[(tracing::Level, String)]| {
        logs.iter()
            .filter(|(level, msg)| *level == tracing::Level::WARN && msg.contains("is cut short"))
            .count()
    };

    let logs = logged(|| assert_eq!(fixed_steps(1.0).count(), 30));
    assert_eq!(cut_warnings(&logs), 0, "{logs:?}");

    let exact = MAX_FIXED_STEPS as f32 * PREWARM_STEP;
    let logs = logged(|| assert_eq!(fixed_steps(exact).count(), MAX_FIXED_STEPS as usize));
    assert_eq!(cut_warnings(&logs), 0, "{logs:?}");

    let logs = logged(|| {
        let steps: Vec<f32> = fixed_steps(exact + 0.01).collect();
        assert_eq!(steps.len(), MAX_FIXED_STEPS as usize);
        assert!(steps.iter().all(|&step| step == PREWARM_STEP));
    });
    assert_eq!(cut_warnings(&logs), 1, "{logs:?}");

    let logs = logged(|| {
        let steps: Vec<f32> = fixed_steps(1.0e6).collect();
        assert_eq!(steps.len(), MAX_FIXED_STEPS as usize);
        assert!(steps.iter().all(|&step| step == PREWARM_STEP));
    });
    assert_eq!(cut_warnings(&logs), 0, "the cut-short warning logs once");
}

#[test]
fn a_prewarm_runs_exactly_one_cycle() {
    // 0.55 s is 16.5 fixed steps; rounding up would run 0.5667 s. The
    // playback time counts the prewarm.
    let mut effect = point_effect(10.0, 10.0);
    effect.lifecycle.duration = Some(0.55);
    effect.lifecycle.looping = true;
    effect.lifecycle.prewarm = true;
    let mut emitter = TestCpuSystem::from_ref(AssetRef::new(AssetId::new()));
    step_3d(&mut emitter, &effect, 0.01, Vector3::ZERO);
    let time = emitter.playback_time();
    assert!(
        (time - 0.56).abs() < 1e-4,
        "one 0.55 s cycle, then the frame's 0.01 s ({time})"
    );
}
