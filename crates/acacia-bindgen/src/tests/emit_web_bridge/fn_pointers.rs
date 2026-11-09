/// Managed code and Rust keep separate function tables in the browser, so a function pointer
/// cannot cross the bridge: the C bridge still declares it, and the JS bridge refuses the call
/// before it reaches Rust.
#[test]
fn a_function_pointer_param_is_refused_by_the_browser_bridge() {
    let model = ApiModel::load_str(
        r#"
[[types]]
name = "u8"
kind = "primitive"

[[types]]
name = "u64"
kind = "primitive"

[[types]]
name = "i32"
kind = "primitive"

[[functions]]
name = "acacia_listen"
returns = "u64"
params = [
    { name = "mode", type = "u8" },
    { name = "callback", type = "fn(u64, i32) -> u8" },
]
"#,
    )
    .unwrap();

    let c = emit_web_bridge_c(&model);
    for expected in [
        "EM_JS(uint64_t, __acacia_web_acacia_listen, (uint8_t mode, uintptr_t callback), {",
        "uint64_t acacia_listen(uint8_t mode, uint8_t (*callback)(uint64_t, int32_t)) {",
        "return (uint64_t)__acacia_web_acacia_listen(mode, (uintptr_t)callback);",
    ] {
        assert!(c.contains(expected), "missing {expected} in\n{c}");
    }

    let mut script = emit_web_bridge_js(&model);
    let spec = js_function_spec(&script, "acacia_listen");
    assert!(spec.contains(r#"{ kind: "fnPointer" }"#), "{spec}");
    script.push_str(
        r#"
let called = false;
const rust = {
  memory: { buffer: new ArrayBuffer(4096) },
  acacia_web_bridge_alloc() { return 512; },
  acacia_web_bridge_free() {},
  acacia_listen() { called = true; return 1n; },
};
const bridge = installAcaciaWebBridge(rust);
let message = 'the call succeeded';
try {
  bridge.invoke('acacia_listen', () => new Uint8Array(4096), () => 0, () => {}, [0, 7]);
} catch (error) {
  message = error.message;
}
if (!message.includes('function pointer') || !message.includes('acacia_listen')) throw new Error(message);
if (called) throw new Error('the refused call reached Rust');
"#,
    );
    run_js_module(&script);
}
