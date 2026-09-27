#[test]
fn foreign_wasm_callbacks_are_rejected_before_heap_access_or_engine_calls() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(r#"
const called = () => { throw new Error('cross-runtime callback escaped the guard'); };
const bridge = installAcaciaWebBridge({
  memory: { buffer: new ArrayBuffer(16) },
  acacia_audio_processor_register_dsp: called,
  acacia_audio_processor_register_spatializer: called,
  acacia_audio_processor_get_count: () => 7,
});
for (const name of ['acacia_audio_processor_register_dsp', 'acacia_audio_processor_register_spatializer']) {
  try { bridge.invoke(name, called, called, called, [64, 4, 128, 256]); }
  catch (error) {
    if (!(error instanceof Error) || !error.message.includes('cannot transfer callbacks between Wasm instances')) throw error;
    continue;
  }
  throw new Error('foreign callback was accepted');
}
if (bridge.invoke('acacia_audio_processor_get_count', () => new Uint8Array(16), called, called, []) !== 7) {
  throw new Error('ordinary registry query was blocked');
}
"#);
    run_js_module(&script);
}
