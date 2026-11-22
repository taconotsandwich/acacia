//! Browser audio output state checks and real-time qualification over prepared fixtures.

use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use acacia_browser_test_support::{Browser, Launch, chrome_for_testing, serve_isolated};
use serde_json::{Value, json};

use super::shared::{Host, build, locked_wasm_bindgen, run};
use acacia_benchmark_support::{record_measurement, set_case};

#[path = "output/processing.rs"]
mod processing;

const FIXTURE: &str = "crates/acacia-audio/tests/fixtures/web-output";
/// The fixture files the page loads, besides the two wasm-bindgen packages.
const PAGE_FILES: [&str; 4] = ["index.html", "fixture.js", "load.js", "signal-meter.js"];
const WASM: &str = "acacia_audio_web_output.wasm";
/// Audio may start only once the page has had a user activation.
const AUTOPLAY_POLICY: &str = "--autoplay-policy=document-user-activation-required";
const READ: &str = "globalThis.audioAcceptance.read()";
const RESUMED: &str = "globalThis.audioAcceptance.read().resumed";
const WAIT: Duration = Duration::from_secs(30);
/// How often [`read_until`] reads the page's state again.
const POLL: Duration = Duration::from_millis(50);
/// How long a suspended context must keep its clock still.
const FROZEN: Duration = Duration::from_millis(350);
/// The measurement runs for about 19 s.
const MEASURE: Duration = Duration::from_secs(60);

pub(crate) fn prepare(root: &Path, destination: &Path) {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "browser fixture preparation is forbidden during benchmark runs"
    );
    let wasm_bindgen = locked_wasm_bindgen(root, FIXTURE);
    let site = destination.join("site");
    fs::create_dir_all(&site)
        .unwrap_or_else(|error| panic!("creating {}: {error}", site.display()));
    for host in [Host::WebAudio, Host::AudioWorklet] {
        let wasm = build(root, FIXTURE, &destination.join(host.build()), WASM, host);
        run(
            Command::new(&wasm_bindgen)
                .args(["--target", "web", "--out-dir"])
                .arg(site.join(host.package()))
                .arg(&wasm),
            &format!("wasm-bindgen for the {} fixture", host.name()),
        );
    }
    for file in PAGE_FILES {
        let source = root.join(FIXTURE).join(file);
        fs::copy(&source, site.join(file))
            .unwrap_or_else(|error| panic!("copying {}: {error}", source.display()));
    }
}

pub(crate) fn execute(root: &Path, destination: &Path, timed: bool) {
    if !timed {
        assert!(
            root.join(FIXTURE).is_dir(),
            "the output fixture belongs to this workspace"
        );
    }
    let chrome = chrome_for_testing().unwrap_or_else(|missing| panic!("{missing}"));
    let site = destination.join("site");
    for file in PAGE_FILES {
        assert!(
            site.join(file).is_file(),
            "web output is not prepared: {file}"
        );
    }
    for host in [Host::WebAudio, Host::AudioWorklet] {
        for file in [
            "acacia_audio_web_output.js",
            "acacia_audio_web_output_bg.wasm",
        ] {
            assert!(
                site.join(host.package()).join(file).is_file(),
                "web output {} is not prepared: {file}",
                host.name()
            );
        }
    }
    let evidence = if timed {
        let output = std::env::var_os("ACACIA_BENCH_OUTPUT")
            .map(std::path::PathBuf::from)
            .expect("ACACIA_BENCH_OUTPUT is required for timed browser output");
        output
            .parent()
            .expect("benchmark output has a parent")
            .join("web-audio-output-evidence")
    } else {
        destination.join("evidence")
    };
    let server = serve_isolated(&site);
    for host in [Host::AudioWorklet, Host::WebAudio] {
        let drift = accept(
            &chrome,
            server.url(),
            host,
            &evidence.join(host.name()),
            timed,
        );
        if timed {
            set_case(&format!("web.audio-output.{}", host.name()));
            record_measurement("nanoseconds", drift * 1_000_000_000.0);
        }
    }
}

/// Presses the fixture's buttons in order under `host` and checks each state
/// the page reads back, then prints one JSON summary line.
fn accept(chrome: &Path, url: &str, host: Host, evidence: &Path, timed: bool) -> f64 {
    let benchmark_case = format!("web.audio-output.{}", host.name());
    let worklet = host == Host::AudioWorklet;
    let mut browser = Browser::launch(
        chrome,
        Launch {
            args: &[AUTOPLAY_POLICY],
            evidence: Some(evidence),
            ..Launch::default()
        },
    );
    browser.navigate(&format!("{url}{}", host.query()));
    browser.wait_for("Boolean(globalThis.audioAcceptance)", WAIT);
    browser.wait_for(&format!("{READ}.contexts.length === 1"), WAIT);
    let initial = state(&mut browser, READ);
    assert_eq!(initial["isolated"], true);
    assert_eq!(initial["resumed"], false);
    assert_eq!(initial["samples"], 0);
    assert_eq!(context_state(&initial), "suspended");
    if worklet {
        assert_eq!(
            initial["workletsBeforeWorkerStart"], 0,
            "the worklet must start only after the render worker's wasm thread started"
        );
    }

    browser.click("#enable");
    browser.wait_for(RESUMED, WAIT);
    let playing = read_until(&mut browser, "the output plays", |state| {
        number(&state["peak"]) > 0.01 && number(&state["devicePeak"]) > 0.01
    });
    let host_workers = u64::from(worklet);
    assert_eq!(context_state(&playing), "running");
    assert!(number(&playing["samples"]) > 0.0);
    assert!(number(&playing["peak"]) > 0.01);
    assert!(number(&playing["devicePeak"]) > 0.01);
    // Observe the actual output path; startup no longer logs a cpal host.
    assert_eq!(playing["worklets"], host_workers);
    assert_eq!(playing["renderWorkers"], host_workers);

    // Suspend the context from outside the engine. A pointer click would also
    // reach the engine's activation listener, whose queued resume can run
    // after this suspend and undo it.
    browser.evaluate("document.querySelector('#suspend').click()");
    let suspended = read_until(&mut browser, "the context suspends", |state| {
        newest_context(state) == "suspended" && state["resumed"] == false
    });
    assert_eq!(context_state(&suspended), "suspended");
    assert_eq!(suspended["resumed"], false);
    if timed {
        thread::sleep(FROZEN);
        let frozen = state(&mut browser, READ);
        record_case_value(
            &benchmark_case,
            "suspended-clock-movement",
            "count",
            (number(&frozen["samples"]) - number(&suspended["samples"])).abs(),
        );
    }

    browser.click("#resume");
    browser.wait_for(RESUMED, WAIT);
    let (advance, missing_frames) = if timed {
        browser.click("#stall");
        browser.wait_for("globalThis.audioAcceptance.getStall() !== null", WAIT);
        let stalled = state(&mut browser, "globalThis.audioAcceptance.getStall()");
        let before = record(&stalled["before"]);
        let after = record(&stalled["after"]);
        let advance = number(&after["samples"]) - number(&before["samples"]);
        assert_eq!(context_state(after), "running");
        if worklet {
            assert!(
                number(&after["devicePeak"]) > 0.01,
                "worklet output must survive a main-thread stall"
            );
            record_case_value(
                &benchmark_case,
                "stall-underrun-frames",
                "count",
                (number(&after["outputUnderrunFrames"]) - number(&before["outputUnderrunFrames"]))
                    .abs(),
            );
        }
        record_case_value(
            &benchmark_case,
            "stall-advance",
            "nanoseconds",
            advance.max(0.0) / number(&after["rate"]) * 1e9,
        );

        let before_delay = state(&mut browser, READ);
        browser.click("#overrun");
        browser.wait_for(
            &format!("{READ}.producerDelays > {}", before_delay["producerDelays"]),
            WAIT,
        );
        if worklet {
            browser.wait_for(
                &format!(
                    "{READ}.outputUnderrunFrames > {}",
                    before_delay["outputUnderrunFrames"]
                ),
                WAIT,
            );
        }
        let after_delay = state(&mut browser, READ);
        assert_eq!(
            number(&after_delay["producerDelays"]) - number(&before_delay["producerDelays"]),
            1.0
        );
        let missing_frames = number(&after_delay["outputUnderrunFrames"])
            - number(&before_delay["outputUnderrunFrames"]);
        if worklet {
            assert!(missing_frames > 0.0);
        }

        (Some(advance), Some(missing_frames))
    } else {
        browser.evaluate("globalThis.audioAcceptance.observeProducerDrop()");
        browser.wait_for(&format!("{READ}.producerProbes === 1"), WAIT);
        (None, None)
    };

    browser.click("#end");
    let ended = read_until(&mut browser, "the session drops its producer", |state| {
        session_ended(state) && state["producerDrops"] != 0
    });
    assert_eq!(ended["alive"], false);
    assert_eq!(
        ended["producerDrops"], 1,
        "producer must release its DSP objects after shutdown"
    );
    assert_eq!(context_state(&ended), "closed");
    assert_eq!(ended["worklets"], 0);
    assert_eq!(ended["renderWorkers"], 0);
    assert!(number(&ended["devicePeak"]) < 0.000001);
    browser.click("#restart");
    browser.click("#enable");
    let restarted = read_until(&mut browser, "the restarted output plays", |state| {
        newest_context(state) == "running" && number(&state["devicePeak"]) > 0.01
    });
    assert_eq!(restarted["alive"], true);
    let contexts = restarted["contexts"].as_array();
    assert_eq!(contexts.map(Vec::len), Some(2));
    assert_eq!(context_state(&restarted), "running");
    if worklet {
        assert_eq!(restarted["workletsBeforeWorkerStart"], 0);
    }
    assert_eq!(restarted["worklets"], playing["worklets"]);
    assert_eq!(restarted["renderWorkers"], playing["renderWorkers"]);
    assert!(number(&restarted["devicePeak"]) > 0.01);
    let (measurement, processing) = if timed {
        browser.click("#measure");
        browser.wait_for(
            "document.querySelector('#measurement').textContent.includes('complete')",
            MEASURE,
        );
        let measurement = state(
            &mut browser,
            "JSON.parse(document.querySelector('#measurement').textContent)",
        );
        assert_eq!(measurement["state"], "complete");
        let phases = measurement["measurements"].as_array();
        assert!(phases.is_some());
        let mut deadline_misses = 0.0;
        let mut underruns = 0.0;
        let mut silent_frames = 0.0;
        let mut discontinuities = 0.0;
        for entry in phases.into_iter().flatten() {
            let phase = record(entry);
            let name = phase["name"].as_str().unwrap_or_default();
            let start = record(&phase["before"]);
            let finish = record(&phase["after"]);
            assert_eq!(
                start["visibility"], finish["visibility"],
                "{name}: visibility changed"
            );
            if !worklet {
                continue;
            }
            deadline_misses += (number(&finish["callbackDeadlineMisses"])
                - number(&start["callbackDeadlineMisses"]))
            .abs();
            underruns += (number(&finish["outputUnderrunFrames"])
                - number(&start["outputUnderrunFrames"]))
            .abs();
            silent_frames += (number(&finish["signal"]["silentFrames"])
                - number(&start["signal"]["silentFrames"]))
            .abs();
            discontinuities += (number(&finish["signal"]["discontinuities"])
                - number(&start["signal"]["discontinuities"]))
            .abs();
        }
        if worklet {
            for (suffix, value) in [
                ("callback-deadline-misses", deadline_misses),
                ("output-underrun-frames", underruns),
                ("silent-frames", silent_frames),
                ("discontinuities", discontinuities),
            ] {
                record_case_value(&benchmark_case, suffix, "count", value);
            }
        }
        let processing = processing::check(&mut browser);
        let minimum_elapsed = processing
            .iter()
            .map(|entry| number(&entry["elapsedSeconds"]))
            .fold(f64::INFINITY, f64::min);
        let maximum_elapsed = processing
            .iter()
            .map(|entry| number(&entry["elapsedSeconds"]))
            .fold(0.0, f64::max);
        record_case_value(
            &benchmark_case,
            "processing-elapsed-min",
            "nanoseconds",
            minimum_elapsed * 1e9,
        );
        record_case_value(
            &benchmark_case,
            "processing-elapsed-max",
            "nanoseconds",
            maximum_elapsed * 1e9,
        );
        (measurement, processing)
    } else {
        (Value::Null, Vec::new())
    };
    let maximum_drift = if timed {
        assert!(
            !processing.is_empty(),
            "processed output made no drift observations"
        );
        maximum_processing_drift(&processing)
    } else {
        0.0
    };
    browser.click("#end");
    let ended_again = read_until(&mut browser, "the restarted session ends", session_ended);
    assert_eq!(context_state(&ended_again), "closed");
    assert_eq!(ended_again["worklets"], 0);
    assert_eq!(ended_again["renderWorkers"], 0);
    assert!(number(&ended_again["devicePeak"]) < 0.000001);
    assert_eq!(browser.errors(), Vec::<String>::new());
    println!(
        "{}",
        json!({
            "host": host.name(),
            "timed": timed,
            "initial": initial,
            "playing": playing,
            "suspended": suspended,
            "ended": ended,
            "restarted": restarted,
            "measurement": measurement,
            "processing": processing,
            "maximumProcessingDriftSeconds": timed.then_some(maximum_drift),
            "stallSamples": advance,
            "missingFrames": missing_frames,
        })
    );
    maximum_drift
}

fn record_case_value(case: &str, suffix: &str, metric: &str, value: f64) {
    set_case(&format!("{case}.{suffix}"));
    record_measurement(metric, value);
    set_case(case);
}

fn maximum_processing_drift(processing: &[Value]) -> f64 {
    processing
        .iter()
        .map(|entry| {
            let before = record(&entry["before"]);
            let after = record(&entry["after"]);
            let elapsed =
                (number(&after["samples"]) - number(&before["samples"])) / number(&after["rate"]);
            let source = (number(&after["position"]) - number(&before["position"])).rem_euclid(4.0);
            (source - elapsed * number(&entry["tempo"])).abs()
        })
        .fold(0.0, f64::max)
}

/// The page's state once `settled` holds for it, read again every POLL for
/// up to WAIT.
fn read_until(browser: &mut Browser, what: &str, settled: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = state(browser, READ);
        if settled(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {WAIT:?} waiting until {what}; last: {state}"
        );
        thread::sleep(POLL);
    }
}

/// Whether the engine has closed the session's context and terminated its
/// render worker.
fn session_ended(state: &Value) -> bool {
    newest_context(state) == "closed" && state["renderWorkers"] == 0
}

/// The object `expression` evaluates to.
fn state(browser: &mut Browser, expression: &str) -> Value {
    let value = browser.evaluate(expression);
    record(&value);
    value
}

/// The newest AudioContext's state, if the page has one.
fn newest_context(state: &Value) -> &str {
    state["contexts"]
        .as_array()
        .and_then(|contexts| contexts.last())
        .and_then(|context| context["state"].as_str())
        .unwrap_or_default()
}

/// The newest AudioContext's state; every older context must be closed.
fn context_state(state: &Value) -> &str {
    let contexts = state["contexts"].as_array();
    let Some((newest, older)) = contexts.and_then(|contexts| contexts.split_last()) else {
        panic!("no AudioContext in {state}");
    };
    for previous in older {
        assert_eq!(record(previous)["state"], "closed");
    }
    record(newest)["state"]
        .as_str()
        .unwrap_or_else(|| panic!("AudioContext state in {state} is not a string"))
}

fn record(value: &Value) -> &Value {
    assert!(value.is_object(), "{value} is not an object");
    value
}

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .unwrap_or_else(|| panic!("{value} is not a finite number"))
}
