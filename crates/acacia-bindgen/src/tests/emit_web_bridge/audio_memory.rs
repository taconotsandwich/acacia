#[test]
fn audio_memory_copy_handles_growth_and_checks_both_ranges_before_writing() {
    let mut script = emit_web_bridge_js(&ApiModel::default());
    script.push_str(include_str!("audio_memory.mjs"));
    run_js_module(&script);
}
