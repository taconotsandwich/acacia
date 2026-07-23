//! Source-level contract for the editor's timeline and animation scrubbers.
//! Both panels drive the playhead value through the Rust-backed `ControlLogic`
//! `linear-value` query instead of hand-rolled pixel-to-seconds arithmetic, so
//! the pointer-to-time mapping shares the one `acacia-ui-controls`
//! implementation every other native control already routes through. The
//! failure this guards against is a scrubber quietly regrowing its own
//! `px-to-seconds` helper (or an inline `mouse-x / px-per-second`), which would
//! drift from that shared math.

/// The timeline scrubber maps the pointer to the playhead through
/// `ControlLogic.linear-value` at both value-producing scrub sites -- the
/// drag-stream (`moved`) and the press (`pointer-event` down) -- and the local
/// `px-to-seconds` helper that used to own that math is deleted entirely (the
/// clip move/trim handlers convert their pixel deltas inline instead, so no
/// legacy helper survives in the panel).
#[test]
fn timeline_scrubber_drives_playhead_from_control_logic() {
    let timeline = include_str!("../../../ui/panels/timeline.slint");

    // The global is imported so `ControlLogic.linear-value` resolves.
    assert!(
        timeline.contains("import { ControlLogic } from \"../logic.slint\";"),
        "timeline.slint must import the ControlLogic global"
    );

    // Both scrub sites (moved stream + pointer-down) route the playhead through
    // the shared query: exactly two calls, no more, no fewer.
    assert_eq!(
        timeline.matches("ControlLogic.linear-value(").count(),
        2,
        "the timeline scrubber must map the pointer through ControlLogic.linear-value \
         at both the moved-stream and pointer-down sites"
    );

    // The retired local helper must be gone -- no legacy pixel->seconds math may
    // survive in the panel.
    assert!(
        !timeline.contains("px-to-seconds"),
        "the local px-to-seconds helper must be deleted; the scrubber uses \
         ControlLogic.linear-value and the clip handlers inline their delta math"
    );
}

/// The animation scrubber maps the pointer to the playhead through
/// `ControlLogic.linear-value` at every scrub site (the ruler TouchArea and the
/// lane TouchArea, each with a `moved` stream and a `pointer-event` press), and
/// the inline `mouse-x / px-per-second` arithmetic those sites used to carry is
/// gone.
#[test]
fn animation_scrubber_drives_playhead_from_control_logic() {
    let animation = include_str!("../../../ui/panels/animation.slint");

    assert!(
        animation.contains("import { ControlLogic } from \"../logic.slint\";"),
        "animation.slint must import the ControlLogic global"
    );

    // Four scrub sites: the ruler TouchArea (moved + down) and the lane
    // TouchArea (moved + down), all routed through the shared query.
    assert_eq!(
        animation.matches("ControlLogic.linear-value(").count(),
        4,
        "every animation scrub site must map the pointer through \
         ControlLogic.linear-value"
    );

    // The hand-rolled inline conversion must be gone from every scrub site.
    assert!(
        !animation.contains("self.mouse-x / root.px-per-second"),
        "the inline mouse-x / px-per-second scrub arithmetic must be replaced by \
         ControlLogic.linear-value"
    );
}
