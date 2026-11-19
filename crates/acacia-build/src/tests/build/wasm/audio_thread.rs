use super::*;

#[test]
fn reused_browser_worker_recreates_wasm_and_releases_memory_views() {
    let source = r#"
import assert from 'node:assert/strict';
let wasmModule, wasmInstance, wasm;
let cachedUint8ArrayMemory0 = null;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedUint8ArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}
function initSync() {
    if (wasm !== undefined) return wasm;
    const exports = {
        __wbindgen_start() { cachedUint8ArrayMemory0 = new Uint8Array(16); },
        __wbindgen_thread_destroy() { throw new Error('TLS must be released on the document thread'); }
    };
    return __wbg_finalize_init({exports}, {});
}
"#;
    let mut source = with_thread_cleanup(source.into()).unwrap();
    source.push_str(
        r#"
let previous;
for (let cycle = 0; cycle < 3; cycle++) {
    const instance = initSync();
    assert.notEqual(instance, previous);
    assert.equal(initSync(), instance);
    assert.ok(cachedUint8ArrayMemory0);
    assert.throws(() => release_audio_thread({}), /does not own/);
    assert.equal(wasm, instance);
    release_audio_thread(instance);
    assert.equal(wasm, undefined);
    assert.equal(wasmInstance, undefined);
    assert.equal(wasmModule, undefined);
    assert.equal(cachedUint8ArrayMemory0, null);
    assert.throws(() => release_audio_thread(instance), /does not own/);
    previous = instance;
}
"#,
    );
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("worker.mjs");
    std::fs::write(&path, source).unwrap();
    let output = std::process::Command::new("node")
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
