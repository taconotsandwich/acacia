//! The `web.audio-output` step: the audio output fixture under the
//! AudioWorklet and WebAudio hosts in the pinned Chrome for Testing.
//!
//! The test builds `crates/acacia-audio/tests/fixtures/web-output` once per
//! host, stages its page and both wasm-bindgen packages under
//! `target/acacia-dev/audio-web-output`, and serves them with
//! `acacia_browser_test_support::serve_isolated`, whose COOP and COEP headers
//! make the page cross-origin isolated. Each host then gets a fresh browser
//! that presses the fixture's buttons in order and checks what the page reads
//! back. The page mutes its output; the checks measure the PCM its audio graph
//! produces.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
    thread,
    time::{Duration, Instant},
};

use acacia_browser_test_support::{Browser, Launch, chrome_for_testing, serve_isolated};
use serde_json::{Value, json};

const FIXTURE: &str = "crates/acacia-audio/tests/fixtures/web-output";
/// The fixture files the page loads, besides the two wasm-bindgen packages.
const PAGE_FILES: [&str; 4] = ["index.html", "fixture.js", "load.js", "signal-meter.js"];
const WASM: &str = "acacia_audio_web_output.wasm";
const WASM_BINDGEN_PATH: &str = "ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH";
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    AudioWorklet,
    WebAudio,
}

impl Host {
    /// The cpal host id the fixture logs.
    fn name(self) -> &'static str {
        match self {
            Self::AudioWorklet => "audioworklet",
            Self::WebAudio => "webaudio",
        }
    }

    /// The query that makes `fixture.js` import this host's package.
    fn query(self) -> &'static str {
        match self {
            Self::AudioWorklet => "?worklet",
            Self::WebAudio => "",
        }
    }

    /// The site folder `fixture.js` imports this host's package from.
    fn package(self) -> &'static str {
        match self {
            Self::AudioWorklet => "pkg-worklet",
            Self::WebAudio => "pkg",
        }
    }

    /// This host's cargo target folder under the step's output folder.
    fn build(self) -> &'static str {
        match self {
            Self::AudioWorklet => "worklet",
            Self::WebAudio => "webaudio",
        }
    }
}

#[test]
#[ignore = "builds the web output fixture and drives it in the pinned Chrome for Testing"]
fn web_audio_output_passes_acceptance_under_both_hosts() {
    let chrome = chrome_for_testing().unwrap_or_else(|missing| panic!("{missing}"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("resolve the workspace root");
    let wasm_bindgen = locked_wasm_bindgen(&root);

    let output = root.join("target/acacia-dev/audio-web-output");
    let site = output.join(process::id().to_string()).join("site");
    fs::create_dir_all(&site)
        .unwrap_or_else(|error| panic!("creating {}: {error}", site.display()));
    for host in [Host::WebAudio, Host::AudioWorklet] {
        let wasm = build(&root, &output.join(host.build()), host);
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

    let server = serve_isolated(&site);
    for host in [Host::AudioWorklet, Host::WebAudio] {
        accept(
            &chrome,
            server.url(),
            host,
            &site.join("evidence").join(host.name()),
        );
    }
}

/// The wasm-bindgen the acceptance.fixture-wasm-bindgen recipe stages, which
/// must be the version the fixture's Cargo.lock binds.
fn locked_wasm_bindgen(root: &Path) -> PathBuf {
    let path = env::var_os(WASM_BINDGEN_PATH)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!(
                "{WASM_BINDGEN_PATH} is not set; the acceptance.fixture-wasm-bindgen recipe \
                 stages the locked wasm-bindgen it names"
            )
        });
    let expected = format!("wasm-bindgen {}", locked_version(root, "wasm-bindgen"));
    let output = Command::new(&path)
        .arg("--version")
        .output()
        .unwrap_or_else(|error| panic!("running {} --version: {error}", path.display()));
    let reported = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && reported.trim_end() == expected,
        "{} reports {reported:?} ({}), but the fixture's Cargo.lock binds {expected}",
        path.display(),
        output.status
    );
    path
}

fn locked_version(root: &Path, package: &str) -> String {
    let path = root.join(FIXTURE).join("Cargo.lock");
    let lock = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let lock = toml::from_str::<toml::Value>(&lock)
        .unwrap_or_else(|error| panic!("parsing {}: {error}", path.display()));
    let versions: Vec<&str> = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|entry| entry.get("name").and_then(toml::Value::as_str) == Some(package))
        .filter_map(|entry| entry.get("version").and_then(toml::Value::as_str))
        .collect();
    match versions.as_slice() {
        [version] => (*version).to_owned(),
        _ => panic!(
            "{} binds {package} at {versions:?}, not at one version",
            path.display()
        ),
    }
}

/// Builds the fixture for `host` into `target_dir` and returns its wasm.
///
/// The worklet shares the wasm memory with the page, so its build rebuilds
/// std with atomics on the nightly the miri-toolchain pin names and adds the
/// target flags acacia-build gives an AudioWorklet build.
fn build(root: &Path, target_dir: &Path, host: Host) -> PathBuf {
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(root)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .args(["build", "--locked", "--manifest-path"])
        .arg(Path::new(FIXTURE).join("Cargo.toml"))
        .args(["--target", "wasm32-unknown-unknown", "--target-dir"])
        .arg(target_dir);
    if host == Host::AudioWorklet {
        cargo
            .args(["--features", "worklet"])
            .env("RUSTUP_TOOLCHAIN", pin(root, "miri-toolchain"))
            .env("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort")
            .env(
                "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS",
                acacia_audio::WEB_WORKLET_RUSTFLAG,
            )
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS");
    }
    run(&mut cargo, &format!("building the {} fixture", host.name()));
    target_dir.join("wasm32-unknown-unknown/debug").join(WASM)
}

fn pin(root: &Path, key: &str) -> String {
    let path = root.join(".config/dev-tools.toml");
    let pins = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    toml::from_str::<toml::Value>(&pins)
        .unwrap_or_else(|error| panic!("parsing {}: {error}", path.display()))
        .get(key)
        .and_then(toml::Value::as_str)
        .unwrap_or_else(|| panic!("{} has no {key} pin", path.display()))
        .to_owned()
}

fn run(command: &mut Command, what: &str) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("starting {what}: {error}"));
    assert!(status.success(), "{what} failed with {status}");
}

/// Presses the fixture's buttons in order under `host` and checks each state
/// the page reads back, then prints one JSON summary line.
fn accept(chrome: &Path, url: &str, host: Host, evidence: &Path) {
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
            initial["contextsBeforeWorkerStart"], 0,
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
    assert_eq!(playing["worklets"], host_workers);
    assert_eq!(playing["renderWorkers"], host_workers);
    let host_line = format!("audio output host {}", host.name());
    assert!(
        browser
            .console()
            .iter()
            .any(|line| line.contains(&host_line))
    );

    // Suspend the context from outside the engine. A pointer click would also
    // reach the engine's activation listener, whose queued resume can run
    // after this suspend and undo it.
    browser.evaluate("document.querySelector('#suspend').click()");
    let suspended = read_until(&mut browser, "the context suspends", |state| {
        newest_context(state) == "suspended" && state["resumed"] == false
    });
    assert_eq!(context_state(&suspended), "suspended");
    assert_eq!(suspended["resumed"], false);
    thread::sleep(FROZEN);
    let frozen = state(&mut browser, READ);
    assert_eq!(frozen["samples"], suspended["samples"]);

    browser.click("#resume");
    browser.wait_for(RESUMED, WAIT);
    browser.click("#stall");
    browser.wait_for("globalThis.audioAcceptance.getStall() !== null", WAIT);
    let stalled = state(&mut browser, "globalThis.audioAcceptance.getStall()");
    let before = record(&stalled["before"]);
    let after = record(&stalled["after"]);
    let advance = number(&after["samples"]) - number(&before["samples"]);
    assert_eq!(context_state(after), "running");
    if worklet {
        assert!(advance >= number(&after["rate"]) * 0.4);
        assert!(
            number(&after["devicePeak"]) > 0.01,
            "worklet output must survive a main-thread stall"
        );
        assert_eq!(
            after["outputUnderrunFrames"], before["outputUnderrunFrames"],
            "main-thread stall must not starve the worklet"
        );
    } else {
        assert_eq!(advance, 0.0);
    }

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
        assert_eq!(restarted["contextsBeforeWorkerStart"], 0);
    }
    assert_eq!(restarted["worklets"], playing["worklets"]);
    assert_eq!(restarted["renderWorkers"], playing["renderWorkers"]);
    assert!(number(&restarted["devicePeak"]) > 0.01);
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
        assert_eq!(
            finish["callbackDeadlineMisses"], start["callbackDeadlineMisses"],
            "{name}: callback deadline"
        );
        assert_eq!(
            finish["outputUnderrunFrames"], start["outputUnderrunFrames"],
            "{name}: missing PCM"
        );
        assert_eq!(
            record(&finish["signal"])["silentFrames"],
            record(&start["signal"])["silentFrames"],
            "{name}: silent output"
        );
        assert_eq!(
            record(&finish["signal"])["discontinuities"],
            record(&start["signal"])["discontinuities"],
            "{name}: discontinuous output"
        );
    }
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
            "initial": initial,
            "playing": playing,
            "suspended": suspended,
            "ended": ended,
            "restarted": restarted,
            "measurement": measurement,
            "stallSamples": advance,
            "missingFrames": missing_frames,
        })
    );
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
        .unwrap_or_else(|| panic!("{value} is not a number"))
}
