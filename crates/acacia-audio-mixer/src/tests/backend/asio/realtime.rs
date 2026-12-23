use super::*;

fn running() -> Realtime {
    let realtime = Realtime::new();
    realtime.listen(48_000);
    realtime
}

#[test]
fn the_host_answers_the_selectors_it_supports() {
    let realtime = running();
    let supported = |selector| realtime.message(selector::SELECTOR_SUPPORTED, selector);
    for selector in [1, 2, 3, 4, 5, 6, 7, 15] {
        assert_eq!(supported(selector), 1, "{selector}");
    }
    for selector in [-1, 0, 8, 9, 14, 16, i32::MAX] {
        assert_eq!(supported(selector), 0, "{selector}");
        assert_eq!(realtime.message(selector, 0), 0, "{selector}");
    }
    assert_eq!(realtime.message(selector::ENGINE_VERSION, 0), 2);
    assert_eq!(realtime.message(selector::SUPPORTS_TIME_INFO, 0), 1);
    assert_eq!(realtime.take_notices(), Notices::empty());
}

#[test]
fn requests_leave_a_notice_and_only_lost_buffers_stop_the_streams() {
    for (selector, notice, stops) in [
        (selector::RESET_REQUEST, Notices::RESET, false),
        (selector::RESYNC_REQUEST, Notices::RESYNC, false),
        (selector::LATENCIES_CHANGED, Notices::LATENCIES, false),
        (selector::OVERLOAD, Notices::OVERLOAD, false),
        (selector::BUFFER_SIZE_CHANGE, Notices::BUFFER_SIZE, true),
    ] {
        let realtime = running();
        assert_eq!(realtime.message(selector, 0), 1);
        assert_eq!(realtime.invalidated(), stops, "{notice:?}");
        assert_eq!(realtime.take_notices(), notice);
        assert_eq!(realtime.take_notices(), Notices::empty());
        let ends = !matches!(notice, Notices::LATENCIES | Notices::OVERLOAD);
        assert_eq!(notice.invalidation().is_some(), ends, "{notice:?}");
    }
}

#[test]
fn a_driver_is_ignored_while_it_starts() {
    let realtime = Realtime::new();
    let ask = || {
        for selector in [
            selector::RESET_REQUEST,
            selector::RESYNC_REQUEST,
            selector::BUFFER_SIZE_CHANGE,
        ] {
            assert_eq!(realtime.message(selector, 0), 1);
        }
        realtime.sample_rate_changed(96_000.0);
        realtime.take_notices()
    };
    assert_eq!(ask(), Notices::empty());
    realtime.listen(48_000);
    assert!(realtime.ignore());
    assert_eq!(ask(), Notices::empty());
    assert!(!realtime.invalidated());
    realtime.listen(48_000);
    assert!(!ask().is_empty());
    assert!(!realtime.ignore(), "invalid streams cannot be restarted");
}

#[test]
fn only_another_sample_rate_ends_the_streams() {
    for rate in [48_000.0, 47_999.5, 48_000.9] {
        let realtime = running();
        realtime.sample_rate_changed(rate);
        assert!(!realtime.invalidated(), "{rate}");
        assert_eq!(realtime.take_notices(), Notices::empty(), "{rate}");
    }
    for rate in [44_100.0, 47_999.0, 48_001.0, 0.0, f64::NAN, f64::INFINITY] {
        let realtime = running();
        realtime.sample_rate_changed(rate);
        assert!(realtime.invalidated(), "{rate}");
        assert_eq!(realtime.take_notices(), Notices::SAMPLE_RATE, "{rate}");
    }
}

#[test]
fn streams_that_failed_while_the_driver_started_stay_invalid() {
    let realtime = Realtime::new();
    realtime.fail(Notices::PANICKED);
    realtime.listen(48_000);
    assert!(realtime.invalidated());
    realtime.close();
    assert!(!realtime.invalidated());
    assert_eq!(realtime.take_notices(), Notices::empty());
}
