use super::*;
use std::time::{Duration, Instant};

#[test]
fn browser_test_exports_use_the_static_project_dispatcher() {
    let tests = super::super::web_bridge::emit_web_browser_exports_cs(true);
    assert!(tests.contains("&global::Acacia.Testing.GeneratedTestBootstrap.Dispatch"));
    let shipping = super::super::web_bridge::emit_web_browser_exports_cs(false);
    assert!(!shipping.contains("Acacia.Testing"));
    assert!(!shipping.contains("BrowserDispatchTests"));
}

#[test]
fn generated_browser_boot_installs_managed_tests_before_the_worker() {
    run_boot(true, true);
}

#[test]
fn missing_managed_test_dispatcher_prevents_worker_startup() {
    run_boot(true, false);
}

#[test]
fn shipping_browser_boot_starts_the_ordinary_runtime() {
    run_boot(false, false);
}

#[test]
fn web_bundle_escapes_html_special_characters_in_title() {
    let dir = tempfile::tempdir().unwrap();
    write_web_bundle_files(
        dir.path(),
        "A & B <C> \"D\" 'E'",
        &PlayerSettings::default(),
        false,
        false,
    )
    .unwrap();
    let index = std::fs::read_to_string(dir.path().join("index.html")).unwrap();
    assert!(
        index.contains("<title>A &amp; B &lt;C&gt; &quot;D&quot; &#39;E&#39;</title>"),
        "{index}"
    );
}

fn run_boot(tests: bool, has_dispatch: bool) {
    for audio_worklet in [false, true] {
        run_boot_case(tests, has_dispatch, audio_worklet);
    }
}

fn run_boot_case(tests: bool, has_dispatch: bool, audio_worklet: bool) {
    let directory = tempfile::tempdir().unwrap();
    for path in ["pkg", "scripts"] {
        std::fs::create_dir_all(directory.path().join(path)).unwrap();
    }
    write_web_bundle_files(
        directory.path(),
        "authored browser",
        &PlayerSettings::default(),
        audio_worklet,
        tests,
    )
    .unwrap();
    std::fs::write(
        directory.path().join("pkg/acacia_runtime.js"),
        r#"export default async function init() { return {}; }
export class WebTestWorker {
  constructor(canvas, data, scripts) {
    if (!globalThis.__acaciaManagedHasScripts()) throw new Error("managed host not installed");
    if (globalThis.expectedAudio && !globalThis.audioInstalled) throw new Error("audio host not installed");
    if (typeof globalThis.__acaciaManagedDispatchTests !== "function") throw new Error("tests not installed");
    globalThis.started = [canvas, data, scripts];
  }
  async exchange(request) { return globalThis.__acaciaManagedDispatchTests(request); }
}
export async function acacia_runtime_run_web(canvas, data, scripts) {
  if (!globalThis.__acaciaManagedHasScripts()) throw new Error("managed host not installed");
  if (globalThis.expectedAudio && !globalThis.audioInstalled) throw new Error("audio host not installed");
  globalThis.started = [canvas, data, scripts];
}
"#,
    )
    .unwrap();
    std::fs::write(
        directory.path().join("scripts/dotnet.js"),
        r#"export const dotnet = {
  withConfigSrc() { return this; },
  withMainAssembly() { return this; },
  withRuntimeOptions(options) { globalThis.runtimeOptions = options; return this; },
  async create() { return { Module: globalThis.managedModule, getAssemblyExports: async () => ({
    Acacia: { Engine: { BrowserManagedExports: globalThis.managedExports } }
  }) }; }
};
"#,
    )
    .unwrap();
    std::fs::write(
        directory.path().join("scripts/acacia_web_bridge.js"),
        r#"export function installAcaciaWebBridge() {}
export async function installAcaciaManagedBridge() {
  await Promise.resolve();
  globalThis.__acaciaManagedHasScripts = () => true;
  return { testDispatcher: globalThis.managedExports.BrowserDispatchTests };
}
export function installAcaciaAudioProducerHost(module) {
  if (module !== globalThis.managedModule) throw new Error("wrong managed audio module");
  if (!globalThis.__acaciaManagedHasScripts()) throw new Error("managed callbacks not ready");
  globalThis.audioInstalled = true;
}
"#,
    )
    .unwrap();
    std::fs::write(
        directory.path().join("scripts/acacia_managed_config.js"),
        "export const mainAssemblyName = 'AuthoredTests';",
    )
    .unwrap();
    std::fs::write(directory.path().join("verify.mjs"), VERIFY_BOOT).unwrap();
    let mut command = std::process::Command::new("node");
    command
        .arg("verify.mjs")
        .arg(tests.to_string())
        .arg(has_dispatch.to_string())
        .arg(audio_worklet.to_string())
        .current_dir(directory.path());
    let result = acacia_process_supervisor::run_captured(
        &mut command,
        "exercise generated browser startup",
        Some(Instant::now() + Duration::from_secs(10)),
        &|| false,
        &[],
    )
    .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
}

// Run under node, which exposes `navigator` through a getter, so the script
// defines its own.
const VERIFY_BOOT: &str = r#"import assert from 'node:assert/strict';
const tests = process.argv[2] === 'true';
const hasDispatch = process.argv[3] === 'true';
globalThis.expectedAudio = process.argv[4] === 'true';
globalThis.managedModule = {};
Object.defineProperty(globalThis, 'navigator', { value: { gpu: { requestAdapter: async () => ({}) } } });
globalThis.fetch = async () => ({ status: 200, ok: true });
globalThis.managedExports = hasDispatch ? {
  BrowserDispatchTests: request => JSON.stringify({ response: JSON.parse(request) })
} : {};
const displayedErrors = [];
globalThis.document = {
  getElementById: id => id === 'acacia-error' ? null : ({ replaceWith() {} }),
  createElement: () => ({ textContent: '', isConnected: false }),
  body: { append(element) { displayedErrors.push(element.textContent); } }
};
const errors = [];
console.error = error => errors.push(String(error));
await import('./main.js');
assert.equal(globalThis.audioInstalled === true, globalThis.expectedAudio);
assert.deepEqual(globalThis.runtimeOptions, globalThis.expectedAudio ? ["--no-jiterpreter-traces-enabled"] : undefined);
if (tests && !hasDispatch) {
  assert.equal(globalThis.started, undefined);
  assert.equal(globalThis.__acaciaTestExchange, undefined);
  assert.match(errors.join('\n'), /managed Player test dispatcher is missing/);
  assert.equal(displayedErrors.length, 1);
  assert.match(displayedErrors[0], /managed Player test dispatcher is missing/);
} else {
  assert.deepEqual(errors, []);
  assert.deepEqual(globalThis.started, ['acacia-canvas', 'data/', 'scripts/']);
  if (tests) {
    const request = { version: 1, request_id: 7, command: 'discover' };
    assert.deepEqual(JSON.parse(await globalThis.__acaciaTestExchange(JSON.stringify(request))), { response: request });
  } else {
    assert.equal(globalThis.__acaciaTestExchange, undefined);
    assert.equal(globalThis.__acaciaManagedDispatchTests, undefined);
  }
}
"#;
