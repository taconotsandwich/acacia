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
fn restyle_preserves_running_animation_clock_or_stops_removed_and_reduced_motion() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #box { opacity: 0.25; }
        #box.anim { animation: fade 1s linear; }
        #box.extra { width: 50px; }
        </style></head><body><div id="box"></div></body></html>"#,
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

    // Reduced motion stops a running animation and restores cascaded base style.
    h.set_class("#box", "anim", true);
    h.step(0.0);
    h.step(0.25);
    assert_close(h.opacity("#box"), 0.25);
    h.set_reduced_motion(true);
    h.step(0.0);
    assert_eq!(h.compositor_opacity("#box"), None);
    assert_close(h.opacity("#box"), 0.25);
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
