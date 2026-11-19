use std::{fs, path::Path, process::Command};

use acacia_browser_test_support::{chrome_for_testing, serve_isolated};

use super::audio_web::{Host, build, locked_wasm_bindgen, run};

const FIXTURE: &str = "crates/acacia-audio/tests/fixtures/web-input";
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

#[test]
#[ignore = "builds browser audio fixtures and runs headless fake-microphone acceptance"]
fn web_audio_input_passes_acceptance_under_both_hosts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    run(
        Command::new("node")
            .current_dir(root.join(FIXTURE))
            .args(["--test", "capture-processor.test.ts"]),
        "capture processor tests",
    );
    let chrome = chrome_for_testing().unwrap();
    let bindgen = locked_wasm_bindgen(&root, FIXTURE);
    let output = root.join("target/acacia-dev/audio-web-input");
    fs::create_dir_all(&output).unwrap();
    for host in [Host::WebAudio, Host::AudioWorklet] {
        let wasm = build(
            &root,
            FIXTURE,
            &output.join(host.build()),
            "acacia_audio_web_input.wasm",
            host,
        );
        let site = tempfile::tempdir_in(&output).unwrap();
        run(
            Command::new(&bindgen)
                .args(["--target", "web", "--out-dir"])
                .arg(site.path().join("pkg"))
                .arg(wasm),
            "bind web input fixture",
        );
        for entry in fs::read_dir(root.join(FIXTURE)).unwrap() {
            let entry = entry.unwrap();
            if entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "js" || extension == "html")
            {
                fs::copy(entry.path(), site.path().join(entry.file_name())).unwrap();
            }
        }
        fs::copy(
            root.join("crates/acacia-audio/src/input/web/processor.js"),
            site.path().join("processor.js"),
        )
        .unwrap();
        let server = serve_isolated(site.path());
        for case in CASES {
            let mut command = Command::new("bun");
            command
                .current_dir(root.join(FIXTURE))
                .arg(case)
                .arg(server.url())
                .env("AGENT_BROWSER_EXECUTABLE_PATH", &chrome)
                .env("AGENT_BROWSER_HEADED", "false")
                .env("AGENT_BROWSER_IDLE_TIMEOUT_MS", "60000");
            if host == Host::AudioWorklet {
                command.arg("--worklet");
            }
            run(&mut command, &format!("{} {case}", host.name()));
        }
    }
}
