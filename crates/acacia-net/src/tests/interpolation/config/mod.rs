use super::*;

#[test]
fn defaults_match_spec() {
    let c = InterpolationConfig::default();
    assert_eq!(c.interpolation_delay, 1);
    assert_eq!(c.extrapolation_cap, 6);
}

#[test]
fn render_clock_only_advances_forward() {
    let mut rc = RenderClock::new();
    rc.observe(5);
    assert_eq!(rc.latest_server_tick, 5);
    rc.observe(3);
    assert_eq!(rc.latest_server_tick, 5);
    rc.observe(7);
    assert_eq!(rc.latest_server_tick, 7);
}

#[test]
fn render_tick_saturates_at_zero() {
    let mut rc = RenderClock::new();
    rc.observe(2);
    assert_eq!(rc.render_tick(1), 1);
    assert_eq!(rc.render_tick(5), 0); // saturating
}
