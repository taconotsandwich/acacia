use super::*;

#[test]
fn keyframe_tracks_progress_fill_direction_iterations_and_play_state() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        @keyframes pulse { 50% { opacity: 0; } }
        #run { opacity: 1; animation: fade 1s linear; }
        #delay { opacity: 0.25; animation: fade 1s linear 0.5s; }
        #delay_back { opacity: 0.25; animation: fade 1s linear 0.5s backwards; }
        #fwd { opacity: 0.25; animation: fade 0.5s linear forwards; }
        #alt { opacity: 0.25; animation: fade 1s linear 2 alternate forwards; }
        #paused { opacity: 1; animation: fade 1s linear; }
        #paused.hold { animation-play-state: paused; }
        #pulse { opacity: 1; animation: pulse 1s linear; }
        #shader_case { opacity: 1; animation: fade 1s linear -0.5s both; }
        </style></head><body>
        <div id="run"></div><div id="delay"></div><div id="delay_back"></div>
        <div id="fwd"></div><div id="alt"></div><div id="paused"></div>
        <div id="pulse"></div><div id="shader_case"></div>
        </body></html>"#,
    );

    // Frame 0 flush:
    assert_close(h.opacity("#run"), 0.0);
    assert_close(h.opacity("#delay"), 0.25); // none fill before delay keeps cascade 0.25
    assert_close(h.opacity("#delay_back"), 0.0); // backwards fills 0% keyframe
    assert_close(h.opacity("#pulse"), 1.0); // filled start 1.0
    assert_eq!(h.compositor_opacity("#pulse"), Some(1.0));
    assert_close(h.opacity("#shader_case"), 0.5);
    assert_eq!(h.compositor_opacity("#shader_case"), Some(0.5));

    // At t = 0.25s:
    h.step_update_only(0.25);
    assert_close(h.opacity("#run"), 0.25);
    assert_close(h.opacity("#delay"), 0.25);
    assert_close(h.opacity("#pulse"), 0.5);
    assert_eq!(h.compositor_opacity("#pulse"), Some(0.5));
    assert!((h.dirty_bits("#pulse") & PAINT_DIRTY_BIT) == 0);

    // Pause #paused at 0.25s.
    assert_close(h.opacity("#paused"), 0.25);
    h.set_class("#paused", "hold", true);
    h.step(0.0);

    // At t = 0.50s: #fwd ends and keeps forwards 1.0; #pulse hits keyframe 0.0 while still moving.
    h.step(0.25);
    assert_close(h.opacity("#fwd"), 1.0);
    assert_close(h.opacity("#pulse"), 0.0);
    assert_eq!(h.compositor_opacity("#pulse"), Some(0.0));
    assert_close(h.opacity("#paused"), 0.25);

    // At t = 0.75s: #delay is 0.25 into its run.
    h.step(0.25);
    assert_close(h.opacity("#run"), 0.75);
    assert_close(h.opacity("#delay"), 0.25);
    assert_close(h.opacity("#paused"), 0.25);

    // Resume #paused at 0.75s, step 0.25s -> 0.50; at t = 1.0s #pulse ends and restores 1.0 with PAINT_DIRTY.
    h.set_class("#paused", "hold", false);
    h.step(0.0);
    assert_close(h.opacity("#paused"), 0.25);
    h.step_update_only(0.25);
    assert_close(h.opacity("#paused"), 0.5);
    assert_close(h.opacity("#pulse"), 1.0);
    assert_eq!(h.compositor_opacity("#pulse"), None);
    assert!((h.dirty_bits("#pulse") & PAINT_DIRTY_BIT) != 0);

    // Settled animation writes nothing more on subsequent frames; at t = 1.5s #alt is reversing at 0.5.
    h.clear_dirty("#pulse");
    h.step(0.5);
    assert!(h.dirty_bits("#pulse") == 0);
    assert_close(h.opacity("#alt"), 0.5);
    h.step(0.5);
    assert_close(h.opacity("#alt"), 0.0);
}

#[test]
fn restyle_preserves_running_animation_clock_and_respects_media_reduced_motion() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #box { opacity: 0.25; }
        #box.anim { animation: fade 1s linear; }
        #box.extra { width: 50px; }
        #calm { opacity: 0.25; }
        #calm.anim { animation: fade 1s linear; }
        @media (prefers-reduced-motion: reduce) {
            #calm.anim { animation: none; }
        }
        </style></head><body><div id="box"></div><div id="calm"></div></body></html>"#,
    );

    h.set_class("#box", "anim", true);
    h.step(0.0);
    h.step(0.5);
    assert_close(h.opacity("#box"), 0.5);

    // Unrelated restyle keeps `fade` running without restarting its clock.
    h.set_class("#box", "extra", true);
    h.step(0.0);
    assert_close(h.width_px("#box"), 50.0);
    assert_close(h.opacity("#box"), 0.5);
    h.step(0.25);
    assert_close(h.opacity("#box"), 0.75);

    // Removing animation stops it and returns cascaded value.
    h.set_class("#box", "anim", false);
    h.step(0.0);
    assert_close(h.opacity("#box"), 0.25);
    assert_eq!(h.compositor_opacity("#box"), None);

    // Reduced motion does not forcibly cancel animations unless
    // `@media (prefers-reduced-motion: reduce)` opts out.
    h.set_class("#box", "anim", true);
    h.set_class("#calm", "anim", true);
    h.step(0.0);
    h.step(0.25);
    assert_close(h.opacity("#box"), 0.25);
    assert_close(h.opacity("#calm"), 0.25);
    h.set_reduced_motion(true);
    h.step(0.0);
    assert_eq!(h.compositor_opacity("#calm"), None);
    assert_close(h.opacity("#calm"), 0.25);
    assert!(h.compositor_opacity("#box").is_some());
    h.step(0.25);
    assert_close(h.opacity("#box"), 0.5);
}

#[test]
fn settled_layout_animation_costs_zero_damage_on_subsequent_frames() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes grow { to { width: 40px; } }
        #box { width: 10px; animation: grow 1s linear forwards; }
        </style></head><body><div id="box"></div></body></html>"#,
    );
    let _ = acacia_ui_mount::test_support::take();
    h.step(2.0);
    assert_close(h.width_px("#box"), 40.0);
    let counters = acacia_ui_mount::test_support::take_counters();
    assert!(counters.get("ui.layout").copied().unwrap_or(0) > 0);
    h.step(1.0);
    assert!(acacia_ui_mount::test_support::take_counters().is_empty());
}

#[test]
fn keyframes_discrete_flip_author_important_and_reduced_motion_reconcile() {
    use acacia_ui_api::motion::{UiAnimTarget, UiKeyframeTrackInput, UiMotionPort};

    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes combo {
            0% {
                opacity: 0.1;
                width: 20px;
                height: 10px;
                visibility: visible;
                transform: translate(0px, 0px);
            }
            100% {
                opacity: 0.9;
                width: 60px;
                height: 50px;
                visibility: hidden;
                transform: translate(40px, 20px);
            }
        }
        #box { opacity: 0.5; width: 40px; height: 20px; visibility: visible; animation: combo 1s linear; }
        #box.imp { opacity: 0.8 !important; width: 90px !important; }
        #tr { opacity: 0.2 !important; transition: opacity 1s linear; }
        #tr.go { opacity: 0.6 !important; }
        </style></head><body><div id="box"></div><div id="tr"></div></body></html>"#,
    );

    let read_style = |h: &UiAppHarness, sel: &str| {
        h.world()
            .resource::<UiDocumentStore>()
            .get(h.canvas)
            .unwrap()
            .style(h.node(sel))
            .clone()
    };

    // Before 50%: discrete visibility stays visible, continuous height/transform advance.
    h.step_update_only(0.49);
    let before = read_style(&h, "#box");
    assert_eq!(before.visibility, acacia_ui_style::Visibility::Visible);
    assert_close(before.opacity, 0.1 + 0.8 * 0.49);
    assert_eq!(before.transform.ops().len(), 1);

    // At 0.50s: discrete visibility flips to hidden.
    h.step_update_only(0.01);
    let mid = read_style(&h, "#box");
    assert_eq!(mid.visibility, acacia_ui_style::Visibility::Hidden);

    // Enabling Author !important overrides @keyframes on opacity and width (clearing compositor_opacity),
    // while non-important height & visibility continue animating.
    h.set_class("#box", "imp", true);
    h.step_update_only(0.0);
    let with_imp = read_style(&h, "#box");
    assert_close(with_imp.opacity, 0.8);
    assert_eq!(h.compositor_opacity("#box"), None);
    assert_close(h.width_px("#box"), 90.0);
    assert_close(h.opacity("#box"), 0.8);
    assert_eq!(with_imp.height, Auto::Px(30.0));
    assert_eq!(with_imp.visibility, acacia_ui_style::Visibility::Hidden);

    // Removing Author !important mid-animation lets @keyframes resume at 0.75s.
    h.set_class("#box", "imp", false);
    h.step_update_only(0.25);
    let resumed = read_style(&h, "#box");
    assert_close(resumed.opacity, 0.7);
    assert_eq!(resumed.width, Auto::Px(50.0));
    assert_eq!(resumed.visibility, acacia_ui_style::Visibility::Hidden);

    // At t = 1.0s (`fill: none`), animation ends and restores cascaded base `visibility: visible`.
    h.step(0.25);
    let finished = read_style(&h, "#box");
    assert_eq!(finished.visibility, acacia_ui_style::Visibility::Visible);
    assert_eq!(finished.width, Auto::Px(40.0));

    // CSS Transitions still animate changes between Author !important values.
    h.set_class("#tr", "go", true);
    h.step(0.0);
    h.step(0.5);
    assert_close(h.opacity("#tr"), 0.4);

    // `reconcile_element_animations(..., reduced_motion = true, ...)` does NOT forcibly purge tracks.
    let anim_host = h.world().resource::<UiMotionPort>().host();
    let box_el = h.element("#box");
    let canvas = h.canvas;
    let fake_track = UiKeyframeTrackInput {
        name: "direct".into(),
        tracks: std::sync::Arc::from([]),
        duration_secs: 1.0,
        delay_secs: 0.0,
        iteration_count: acacia_ui_api::motion::UiIterationCount::Finite(1.0),
        direction: acacia_ui_api::motion::UiPlaybackDirection::Normal,
        fill: acacia_ui_api::motion::UiFillMode::None,
        play_state: acacia_ui_api::motion::UiPlayState::Running,
        timing: acacia_curve::Ease::Linear,
    };
    let suppressed: &[UiAnimTarget] = &[];
    anim_host.reconcile_element_animations(
        h.world_mut(),
        canvas,
        acacia_core::ClockId::REAL,
        box_el,
        true,
        &[fake_track],
    );
    anim_host.reconcile_element_transitions(
        h.world_mut(),
        canvas,
        acacia_core::ClockId::REAL,
        box_el,
        true,
        suppressed,
        &[],
    );
    assert!(anim_host.has_moving_tracks(h.world(), canvas));
}
