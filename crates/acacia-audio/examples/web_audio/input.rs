//! Browser capture qualification over fixtures prepared for both web hosts.

use std::{fs, path::Path, process::Command};

use acacia_benchmark_support::{record_measurement, set_case};
use acacia_browser_test_support::chrome_for_testing;
use acacia_web_bundle_server::{WebBundleServer, WebBundleServerOptions};
use serde_json::Value;

use super::shared::{Host, build, locked_wasm_bindgen, run};

const FIXTURE: &str = "crates/acacia-audio/tests/fixtures/web-input";
const WASM: &str = "acacia_audio_web_input.wasm";
const CAPTURE_TONE: &str = "capture-tone.wav";
const CAPTURE_TONE_PATH: &str = "ACACIA_AUDIO_CAPTURE_TONE_PATH";
const CASES: &[&str] = &[
    "acceptance.ts",
    "capture-pool-acceptance.ts",
    "input-mode-acceptance.ts",
    "manual-stream-acceptance.ts",
    "output-acceptance.ts",
    "output-mode-acceptance.ts",
    "output-recovery-acceptance.ts",
    "output-selection-acceptance.ts",
    "midi-acceptance.ts",
];

#[cfg_attr(test, allow(dead_code))]
pub(crate) fn prepare(root: &Path, destination: &Path) {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "browser fixture preparation is forbidden during benchmark runs"
    );
    fs::create_dir_all(destination).unwrap_or_else(|error| panic!("creating {}: {error}", destination.display()));
    prepare_capture_tone(&destination.join(CAPTURE_TONE));
    let bindgen = locked_wasm_bindgen(root, FIXTURE);
    for host in [Host::WebAudio, Host::AudioWorklet] {
        let output = destination.join(host.build());
        let wasm = build(root, FIXTURE, &output.join("build"), WASM, host);
        let site = output.join("site");
        fs::create_dir_all(&site).unwrap_or_else(|error| panic!("creating {}: {error}", site.display()));
        run(
            Command::new(&bindgen)
                .args(["--target", "web", "--out-dir"])
                .arg(site.join("pkg"))
                .arg(wasm),
            &format!("binding the {} input fixture", host.name()),
        );
        for entry in fs::read_dir(root.join(FIXTURE)).expect("read input fixture sources") {
            let entry = entry.expect("read input fixture source");
            if entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "js" || extension == "html" || extension == "ts")
            {
                fs::copy(entry.path(), site.join(entry.file_name()))
                    .unwrap_or_else(|error| panic!("staging {}: {error}", entry.path().display()));
            }
        }
        fs::copy(
            root.join("crates/acacia-audio-io/src/input/web/processor.js"),
            site.join("processor.js"),
        )
        .expect("stage the capture worklet");
    }
}

fn prepare_capture_tone(path: &Path) {
    const RATE: u32 = 48_000;
    const FRAMES: u32 = RATE * 2;
    const DATA_BYTES: u32 = FRAMES * 2;
    let mut wav = Vec::with_capacity(44 + DATA_BYTES as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + DATA_BYTES).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&DATA_BYTES.to_le_bytes());
    for frame in 0..FRAMES {
        let phase = 2.0 * std::f64::consts::PI * 440.0 * f64::from(frame) / f64::from(RATE);
        let value = phase.sin() * 0.5;
        // JavaScript's Math.round rounds a negative tie toward positive infinity.
        let sample = (value * 32_767.0 + 0.5).floor() as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, wav).unwrap_or_else(|error| panic!("preparing {}: {error}", path.display()));
}

pub(crate) fn execute(root: &Path, destination: &Path, timed: bool) {
    if !timed {
        run(
            Command::new("node")
                .current_dir(root.join(FIXTURE))
                .args(["--test", "capture-processor.test.ts"]),
            "capture processor tests",
        );
    }

    let tone = destination
        .join(CAPTURE_TONE)
        .canonicalize()
        .expect("web input capture tone is not prepared");
    assert!(tone.is_file(), "the prepared capture tone is not a file");
    let chrome = chrome_for_testing().unwrap_or_else(|missing| panic!("{missing}"));
    for host in [Host::WebAudio, Host::AudioWorklet] {
        let site = destination.join(host.build()).join("site");
        for file in [
            "index.html",
            "fixture.js",
            "wait.js",
            "browser.ts",
            "processor.js",
            "pkg/acacia_audio_web_input.js",
            "pkg/acacia_audio_web_input_bg.wasm",
        ]
        .into_iter()
        .chain(CASES.iter().copied())
        {
            assert!(
                site.join(file).is_file(),
                "web input {} is not prepared: {file}",
                host.name()
            );
        }
        let server = WebBundleServer::start(&site, WebBundleServerOptions::default())
            .unwrap_or_else(|error| panic!("serving web input {}: {error}", host.name()));
        let mut captured_frames = None;
        for case in CASES {
            let mut command = Command::new("node");
            command
                .current_dir(&site)
                .arg(case)
                .arg(server.url())
                .env("ACACIA_CHROME_FOR_TESTING_PATH", &chrome)
                .env(CAPTURE_TONE_PATH, &tone)
                .env("ACACIA_AUDIO_INPUT_TIMED", if timed { "1" } else { "0" });
            if host == Host::AudioWorklet {
                command.arg("--worklet");
            }
            let output = command
                .output()
                .unwrap_or_else(|error| panic!("starting {} {case}: {error}", host.name()));
            let stdout = String::from_utf8_lossy(&output.stdout);
            print!("{stdout}");
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            assert!(
                output.status.success(),
                "{} {case} failed with {}",
                host.name(),
                output.status
            );
            if *case == "acceptance.ts" {
                let report = stdout
                    .lines()
                    .rev()
                    .find_map(|line| serde_json::from_str::<Value>(line).ok())
                    .expect("input acceptance produced no JSON capture report");
                let bytes = |key: &str| {
                    report["captureMemory"][key]
                        .as_str()
                        .and_then(|value| value.parse::<u64>().ok())
                        .or_else(|| report["captureMemory"][key].as_u64())
                        .expect("capture memory counter missing")
                };
                captured_frames = Some(
                    bytes("activeBytes")
                        .checked_sub(bytes("baselineBytes"))
                        .expect("active capture memory is below baseline"),
                );
            }
        }
        if !timed {
            continue;
        }
        set_case(&format!("web.audio-input.{}", host.name()));
        record_measurement(
            "bytes",
            captured_frames.expect("input acceptance memory was not measured") as f64,
        );
    }
}
