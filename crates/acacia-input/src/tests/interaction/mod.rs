use super::*;

fn val_on() -> ActionValue {
    ActionValue::Bool(true)
}
fn val_off() -> ActionValue {
    ActionValue::Bool(false)
}

// -- Parser --

#[test]
fn parse_hold() {
    assert_eq!(
        parse_interaction("Hold(0.4)").unwrap(),
        InteractionDescriptor::Hold { duration: 0.4 }
    );
}

#[test]
fn parse_tap() {
    assert_eq!(
        parse_interaction("Tap(0.2)").unwrap(),
        InteractionDescriptor::Tap { duration: 0.2 }
    );
}

#[test]
fn parse_slow_tap() {
    assert_eq!(
        parse_interaction("SlowTap(0.5)").unwrap(),
        InteractionDescriptor::SlowTap { duration: 0.5 }
    );
}

#[test]
fn parse_multi_tap() {
    assert_eq!(
        parse_interaction("MultiTap(2, 0.3)").unwrap(),
        InteractionDescriptor::MultiTap {
            tap_count: 2,
            tap_delay: 0.3
        }
    );
}

#[test]
fn parse_press_modes() {
    assert_eq!(
        parse_interaction("Press(PressOnly)").unwrap(),
        InteractionDescriptor::Press {
            mode: PressMode::PressOnly
        }
    );
    assert_eq!(
        parse_interaction("Press(ReleaseOnly)").unwrap(),
        InteractionDescriptor::Press {
            mode: PressMode::ReleaseOnly
        }
    );
    assert_eq!(
        parse_interaction("Press(PressAndRelease)").unwrap(),
        InteractionDescriptor::Press {
            mode: PressMode::PressAndRelease
        }
    );
}

#[test]
fn parse_threshold() {
    assert_eq!(
        parse_interaction("Threshold(press=0.5, release=0.45)").unwrap(),
        InteractionDescriptor::Threshold {
            press: 0.5,
            release: 0.45
        }
    );
    assert_eq!(
        parse_interaction("Threshold(release=0.2, press=0.4)").unwrap(),
        InteractionDescriptor::Threshold {
            press: 0.4,
            release: 0.2
        }
    );
}

#[test]
fn parse_threshold_rejects_invalid_values() {
    assert!(parse_interaction("Threshold(press=0.5)").is_err());
    assert!(parse_interaction("Threshold(press=0.5, release=0.6)").is_err());
    assert!(parse_interaction("Threshold(press=0.5, release=0.5)").is_err());
    assert!(parse_interaction("Threshold(press=0.0, release=0.0)").is_err());
    assert!(parse_interaction("Threshold(0.5, 0.4)").is_err());
}

#[test]
fn parse_unknown_returns_error() {
    assert!(parse_interaction("FooBar(1.0)").is_err());
}

// -- Hold --

#[test]
fn hold_started_then_performed_after_duration() {
    let mut hold = HoldInteraction::new(0.4);
    let dt = 1.0 / 60.0;

    // Frame 0: press — Started
    assert_eq!(
        hold.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );

    // Frames 1..23 (time < 0.4): no emission
    for i in 1..24 {
        let t = i as f64 * dt;
        assert_eq!(hold.process(val_on(), true, t, dt), None);
    }

    // Frame 24 (time = 0.4): Performed
    let t = 24.0 * dt;
    assert_eq!(
        hold.process(val_on(), true, t, dt),
        Some(ActionPhase::Performed)
    );
}

#[test]
fn hold_canceled_on_early_release() {
    let mut hold = HoldInteraction::new(0.4);
    let dt = 1.0 / 60.0;

    assert_eq!(
        hold.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Release at frame 5 (time ~0.083, well before 0.4)
    assert_eq!(
        hold.process(val_off(), false, 5.0 * dt, dt),
        Some(ActionPhase::Canceled)
    );
}

#[test]
fn hold_canceled_after_held_and_released() {
    let mut hold = HoldInteraction::new(0.1);
    let dt = 1.0 / 60.0;

    assert_eq!(
        hold.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Reach Performed
    assert_eq!(
        hold.process(val_on(), true, 0.1, dt),
        Some(ActionPhase::Performed)
    );
    // Now in Held state — still held
    assert_eq!(hold.process(val_on(), true, 0.2, dt), None);
    // Release
    assert_eq!(
        hold.process(val_off(), false, 0.3, dt),
        Some(ActionPhase::Canceled)
    );
}

// -- Tap --

#[test]
fn tap_performed_on_quick_release() {
    let mut tap = TapInteraction::new(0.2);
    let dt = 1.0 / 60.0;

    assert_eq!(
        tap.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Release at 0.1s (within 0.2s window)
    assert_eq!(
        tap.process(val_off(), false, 0.1, dt),
        Some(ActionPhase::Performed)
    );
}

#[test]
fn tap_canceled_if_held_too_long() {
    let mut tap = TapInteraction::new(0.2);
    let dt = 1.0 / 60.0;

    assert_eq!(
        tap.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Still held at 0.2s — Canceled
    assert_eq!(
        tap.process(val_on(), true, 0.2, dt),
        Some(ActionPhase::Canceled)
    );
}

#[test]
fn tap_canceled_on_late_release() {
    let mut tap = TapInteraction::new(0.2);
    let dt = 1.0 / 60.0;

    assert_eq!(
        tap.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Frames pass without exceeding threshold check
    assert_eq!(tap.process(val_on(), true, 0.1, dt), None);
    // Release at 0.25s (after 0.2s window)
    assert_eq!(
        tap.process(val_off(), false, 0.25, dt),
        Some(ActionPhase::Canceled)
    );
}

// -- SlowTap --

#[test]
fn slow_tap_performed_on_late_release() {
    let mut st = SlowTapInteraction::new(0.5);
    let dt = 1.0 / 60.0;

    assert_eq!(
        st.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    assert_eq!(st.process(val_on(), true, 0.3, dt), None);
    // Release at 0.6s (after 0.5s minimum)
    assert_eq!(
        st.process(val_off(), false, 0.6, dt),
        Some(ActionPhase::Performed)
    );
}

#[test]
fn slow_tap_canceled_on_early_release() {
    let mut st = SlowTapInteraction::new(0.5);
    let dt = 1.0 / 60.0;

    assert_eq!(
        st.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Release at 0.3s (before 0.5s minimum)
    assert_eq!(
        st.process(val_off(), false, 0.3, dt),
        Some(ActionPhase::Canceled)
    );
}

// -- MultiTap --

#[test]
fn multi_tap_two_taps_performed() {
    let mut mt = MultiTapInteraction::new(2, 0.3);
    let dt = 1.0 / 60.0;

    // Tap 1: press
    assert_eq!(
        mt.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Tap 1: release
    assert_eq!(mt.process(val_off(), false, 0.05, dt), None);
    // Tap 2: press within gap delay — count reaches 2 -> Performed
    assert_eq!(
        mt.process(val_on(), true, 0.15, dt),
        Some(ActionPhase::Performed)
    );
}

#[test]
fn multi_tap_timeout_in_gap_cancels() {
    let mut mt = MultiTapInteraction::new(2, 0.3);
    let dt = 1.0 / 60.0;

    // Tap 1
    assert_eq!(
        mt.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    assert_eq!(mt.process(val_off(), false, 0.05, dt), None);
    // Gap timeout at 0.4s (exceeds 0.3s tap_delay)
    assert_eq!(
        mt.process(val_off(), false, 0.4, dt),
        Some(ActionPhase::Canceled)
    );
}

#[test]
fn multi_tap_held_too_long_cancels() {
    let mut mt = MultiTapInteraction::new(2, 0.3);
    let dt = 1.0 / 60.0;

    assert_eq!(
        mt.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Hold past tap_delay
    assert_eq!(
        mt.process(val_on(), true, 0.3, dt),
        Some(ActionPhase::Canceled)
    );
}

#[test]
fn multi_tap_three_taps() {
    let mut mt = MultiTapInteraction::new(3, 0.3);
    let dt = 1.0 / 60.0;

    // Tap 1
    assert_eq!(
        mt.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    assert_eq!(mt.process(val_off(), false, 0.05, dt), None);
    // Tap 2
    assert_eq!(mt.process(val_on(), true, 0.15, dt), None);
    assert_eq!(mt.process(val_off(), false, 0.2, dt), None);
    // Tap 3 — reaches count
    assert_eq!(
        mt.process(val_on(), true, 0.3, dt),
        Some(ActionPhase::Performed)
    );
}

// -- Press --

#[test]
fn press_only_started_then_performed() {
    let mut p = PressInteraction::new(PressMode::PressOnly);
    let dt = 1.0 / 60.0;

    // Frame 1: press — Started
    assert_eq!(
        p.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Frame 2: still held — Performed (immediate follow-up)
    assert_eq!(
        p.process(val_on(), true, dt, dt),
        Some(ActionPhase::Performed)
    );
    // Frame 3: still held — nothing
    assert_eq!(p.process(val_on(), true, 2.0 * dt, dt), None);
    // Release: nothing (PressOnly)
    assert_eq!(p.process(val_off(), false, 0.2, dt), None);
    // Can fire again
    assert_eq!(
        p.process(val_on(), true, 0.3, dt),
        Some(ActionPhase::Started)
    );
    assert_eq!(
        p.process(val_on(), true, 0.3 + dt, dt),
        Some(ActionPhase::Performed)
    );
}

#[test]
fn release_only_performed_on_release() {
    let mut p = PressInteraction::new(PressMode::ReleaseOnly);
    let dt = 1.0 / 60.0;

    // Press: Started
    assert_eq!(
        p.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Release: Performed
    assert_eq!(
        p.process(val_off(), false, 0.1, dt),
        Some(ActionPhase::Performed)
    );
}

#[test]
fn press_and_release_started_then_performed_on_both() {
    let mut p = PressInteraction::new(PressMode::PressAndRelease);
    let dt = 1.0 / 60.0;

    // Press — Started first
    assert_eq!(
        p.process(val_on(), true, 0.0, dt),
        Some(ActionPhase::Started)
    );
    // Next frame — Performed
    assert_eq!(
        p.process(val_on(), true, dt, dt),
        Some(ActionPhase::Performed)
    );
    // Release — Performed again
    assert_eq!(
        p.process(val_off(), false, 0.1, dt),
        Some(ActionPhase::Performed)
    );
}

// -- Threshold --

#[test]
fn threshold_hysteresis_prevents_flicker_between_press_and_release() {
    let mut threshold = ThresholdInteraction::new(0.5, 0.45);
    let dt = 1.0 / 60.0;

    assert_eq!(
        threshold.process(ActionValue::Axis(0.49), true, 0.0, dt),
        None
    );
    assert_eq!(
        threshold.process(ActionValue::Axis(0.5), true, 0.016, dt),
        Some(ActionPhase::Started)
    );
    assert_eq!(
        threshold.process(ActionValue::Axis(0.48), true, 0.033, dt),
        Some(ActionPhase::Performed)
    );
    assert_eq!(
        threshold.process(ActionValue::Axis(0.46), true, 0.050, dt),
        Some(ActionPhase::Performed)
    );
    assert_eq!(
        threshold.process(ActionValue::Axis(0.45), true, 0.066, dt),
        Some(ActionPhase::Canceled)
    );
    assert_eq!(
        threshold.process(ActionValue::Axis(0.47), true, 0.083, dt),
        None
    );
}

#[test]
fn threshold_uses_custom_actuation_amount() {
    let mut threshold = ThresholdInteraction::new(0.5, 0.45);
    let dt = 1.0 / 60.0;

    assert_eq!(
        threshold.process(
            ActionValue::custom_with_actuation(1, 2, false, 0.49, [1]),
            true,
            0.0,
            dt,
        ),
        None
    );
    assert_eq!(
        threshold.process(
            ActionValue::custom_with_actuation(1, 2, true, 0.5, [1]),
            true,
            0.016,
            dt,
        ),
        Some(ActionPhase::Started)
    );
    assert_eq!(
        threshold.process(
            ActionValue::custom_with_actuation(1, 2, false, 0.48, [1]),
            false,
            0.033,
            dt,
        ),
        Some(ActionPhase::Performed)
    );
}

// -- Descriptor factory --

#[test]
fn descriptor_create_hold() {
    let desc = InteractionDescriptor::Hold { duration: 0.5 };
    let mut interaction = desc.create();
    // Verify it behaves as a Hold
    assert_eq!(
        interaction.process(val_on(), true, 0.0, 0.016),
        Some(ActionPhase::Started)
    );
}

// -- Reset --

#[test]
fn reset_returns_to_idle() {
    let mut hold = HoldInteraction::new(0.4);
    hold.process(val_on(), true, 0.0, 0.016);
    hold.reset();
    // After reset, pressing again should give Started (back to Idle)
    assert_eq!(
        hold.process(val_on(), true, 1.0, 0.016),
        Some(ActionPhase::Started)
    );
}
