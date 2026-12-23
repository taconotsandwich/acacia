use acacia_app::engine::{LaunchKey, LaunchValuesState};

use super::*;

const TIME_KEYS: [&str; 2] = [LATENCY_KEY, JITTER_KEY];

fn from_launch(pairs: &[(&str, &str)]) -> (LinkConditions, Vec<NetError>) {
    let mut values = LaunchValues::default();
    for (key, value) in pairs {
        LaunchValuesState::of_mut(&mut values).set(LaunchKey::new(key).expect("a valid key"), *value);
    }
    LinkConditions::from_launch(&values)
}

/// The conditions with one time key set.
fn with_time(key: &str, milliseconds: u64) -> LinkConditions {
    let time = Duration::from_millis(milliseconds);
    if key == LATENCY_KEY {
        LinkConditions {
            latency: time,
            ..LinkConditions::default()
        }
    } else {
        LinkConditions {
            jitter: time,
            ..LinkConditions::default()
        }
    }
}

#[test]
fn a_key_that_is_not_set_is_zero() {
    let nothing = LinkConditions {
        latency: Duration::ZERO,
        jitter: Duration::ZERO,
        loss_percent: 0.0,
    };
    assert_eq!(LinkConditions::default(), nothing);
    assert_eq!(from_launch(&[]), (nothing, vec![]));
}

#[test]
fn each_key_sets_its_own_condition() {
    let (conditions, errors) = from_launch(&[
        ("net.sim.latency", "120"),
        ("net.sim.jitter", "15"),
        ("net.sim.loss", "2.5"),
    ]);
    assert_eq!(
        conditions,
        LinkConditions {
            latency: Duration::from_millis(120),
            jitter: Duration::from_millis(15),
            loss_percent: 2.5,
        }
    );
    assert_eq!(errors, []);
}

#[test]
fn latency_and_jitter_are_whole_milliseconds_up_to_ten_thousand() {
    for key in TIME_KEYS {
        for (text, milliseconds) in [("0", 0), ("1", 1), ("0250", 250), ("9999", 9_999), ("10000", 10_000)] {
            assert_eq!(
                from_launch(&[(key, text)]),
                (with_time(key, milliseconds), vec![]),
                "{key} {text:?}"
            );
        }
    }
}

#[test]
fn any_other_time_is_refused_and_counts_as_not_set() {
    for key in TIME_KEYS {
        for text in [
            "",
            " ",
            "10001",
            "+5",
            "-5",
            "1.5",
            "5ms",
            " 5",
            "5 ",
            "1e3",
            "0x10",
            "1_000",
            "five",
            "\u{0665}",
            "99999999999999999999999999",
        ] {
            assert_eq!(
                from_launch(&[(key, text)]),
                (LinkConditions::default(), vec![needs(key, TIME_FORM)]),
                "{key} {text:?}"
            );
        }
    }
}

#[test]
fn loss_is_a_percentage_below_a_hundred() {
    for (text, loss_percent) in [
        ("0", 0.0),
        ("0.0", 0.0),
        ("2", 2.0),
        ("0.5", 0.5),
        ("12.25", 12.25),
        ("99", 99.0),
        ("99.9", 99.9),
    ] {
        let expected = LinkConditions {
            loss_percent,
            ..LinkConditions::default()
        };
        assert_eq!(from_launch(&[(LOSS_KEY, text)]), (expected, vec![]), "{text:?}");
    }
}

#[test]
fn any_other_loss_is_refused_and_counts_as_not_set() {
    for text in [
        "",
        " ",
        ".",
        ".5",
        "5.",
        "100",
        "100.0",
        "100.5",
        "99.9999999999999",
        "1000",
        "+1",
        "-1",
        "1e1",
        "1.+5",
        "inf",
        "nan",
        "NaN",
        " 1",
        "1 ",
        "1%",
        "1.2.3",
        "1,5",
    ] {
        assert_eq!(
            from_launch(&[(LOSS_KEY, text)]),
            (LinkConditions::default(), vec![needs(LOSS_KEY, LOSS_FORM)]),
            "{text:?}"
        );
    }
}

#[test]
fn a_refused_key_leaves_the_others_and_its_error_names_the_key_and_the_form_only() {
    let (conditions, errors) = from_launch(&[
        ("net.sim.latency", "s3cret"),
        ("net.sim.jitter", "15"),
        ("net.sim.loss", "s3cret"),
    ]);
    assert_eq!(conditions, with_time(JITTER_KEY, 15));

    let messages: Vec<String> = errors.iter().map(NetError::to_string).collect();
    let [latency, loss] = messages.as_slice() else {
        panic!("unexpected errors {messages:?}");
    };
    assert!(
        latency.contains("`net.sim.latency` needs a whole number of milliseconds from 0 to 10000"),
        "{latency}"
    );
    assert!(
        loss.contains("`net.sim.loss` needs a percentage from 0 to below 100"),
        "{loss}"
    );
    assert!(!latency.contains("s3cret") && !loss.contains("s3cret"));
}

#[test]
fn a_changed_condition_leaves_the_others() {
    let before = LinkConditions {
        latency: Duration::from_millis(120),
        jitter: Duration::from_millis(15),
        loss_percent: 2.5,
    };
    let latency = Duration::from_millis(40);
    let jitter = Duration::from_millis(7);
    let loss_percent = 0.5;
    assert_eq!(before.with(None, None, None), Ok(before));
    assert_eq!(
        before.with(Some(40), None, None),
        Ok(LinkConditions { latency, ..before })
    );
    assert_eq!(
        before.with(None, Some(7), None),
        Ok(LinkConditions { jitter, ..before })
    );
    assert_eq!(
        before.with(None, None, Some(0.5)),
        Ok(LinkConditions { loss_percent, ..before })
    );
    assert_eq!(
        before.with(Some(40), Some(7), Some(0.5)),
        Ok(LinkConditions {
            latency,
            jitter,
            loss_percent,
        })
    );
    assert_eq!(
        before.with(Some(0), Some(0), Some(0.0)),
        Ok(LinkConditions::default()),
        "zero is a value, not one left out"
    );
}

#[test]
fn a_changed_condition_has_the_limits_and_the_errors_of_its_launch_key() {
    let changed = |key: &str, text: &str| {
        let nothing = LinkConditions::default();
        match key {
            LATENCY_KEY => nothing.with(text.parse().ok(), None, None),
            JITTER_KEY => nothing.with(None, text.parse().ok(), None),
            _ => nothing.with(None, None, text.parse().ok()),
        }
    };
    let same = |key: &str, text: &str| {
        let (conditions, mut errors) = from_launch(&[(key, text)]);
        let launched = errors.pop().map_or(Ok(conditions), Err);
        assert_eq!(changed(key, text), launched, "{key} {text:?}");
        launched.is_ok()
    };
    for key in TIME_KEYS {
        for text in ["0", "10000"] {
            assert!(same(key, text), "{key} {text:?}");
        }
        for text in ["10001", "4294967295"] {
            assert!(!same(key, text), "{key} {text:?}");
        }
    }
    for text in ["0", "0.5", "99.9"] {
        assert!(same(LOSS_KEY, text), "{text:?}");
    }
    for text in ["-0.5", "100", "1000", "inf", "NaN"] {
        assert!(!same(LOSS_KEY, text), "{text:?}");
    }
}

#[test]
fn one_condition_outside_its_limits_refuses_them_all() {
    let before = with_time(JITTER_KEY, 15);
    assert_eq!(
        before.with(Some(40), Some(10_001), Some(100.0)),
        Err(needs(JITTER_KEY, TIME_FORM))
    );
    assert_eq!(
        before.with(Some(40), Some(7), Some(100.0)),
        Err(needs(LOSS_KEY, LOSS_FORM))
    );
}
