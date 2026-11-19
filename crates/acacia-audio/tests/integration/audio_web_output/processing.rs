use super::{Browser, READ, Value, number, read_until, state};
use std::{thread, time::Duration};

pub(super) fn check(browser: &mut Browser) -> Vec<Value> {
    let mut evidence = Vec::new();
    for (quality, effect) in [(0, false), (1, false), (2, false), (1, true)] {
        let latency = browser.evaluate(&format!(
            "globalThis.audioAcceptance.startProcessing({quality}, {effect})"
        ));
        assert!(number(&latency) > 0.0);
        evidence.push(measure(browser, 880.0, if effect { 1.0 } else { 0.75 }));
        browser.evaluate("globalThis.audioAcceptance.changeProcessing()");
        evidence.push(measure(browser, 220.0, if effect { 1.0 } else { 1.5 }));
    }
    evidence
}

fn measure(browser: &mut Browser, frequency: f64, tempo: f64) -> Value {
    let commanded = state(browser, READ);
    let samples = number(&commanded["samples"]);
    let before = read_until(browser, "processed PCM reaches the output", |state| {
        number(&state["samples"]) - samples > number(&state["rate"]) * 0.4
            && state["signal"]["frequency"]
                .as_f64()
                .is_some_and(|actual| (actual - frequency).abs() < 12.0)
            && state["signal"]["rms"]
                .as_f64()
                .is_some_and(|rms| rms > 0.01)
    });
    thread::sleep(Duration::from_millis(350));
    let after = state(browser, READ);
    let elapsed = (number(&after["samples"]) - number(&before["samples"])) / number(&after["rate"]);
    let source = (number(&after["position"]) - number(&before["position"])).rem_euclid(4.0);
    assert!(
        elapsed > 0.1 && elapsed < 1.0,
        "measurement stalled: {before} -> {after}"
    );
    assert!(
        (source - elapsed * tempo).abs() < 0.02,
        "source clock drift: {before} -> {after}"
    );
    assert!(
        (number(&after["signal"]["frequency"]) - frequency).abs() < 12.0,
        "wrong pitch: {after}"
    );
    assert!(
        number(&after["signal"]["rms"]) > 0.01,
        "silent processed PCM: {after}"
    );
    serde_json::json!({"frequency": frequency, "tempo": tempo, "before": before, "after": after})
}
