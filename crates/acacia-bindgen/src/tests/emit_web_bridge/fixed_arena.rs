#[test]
fn fixed_arena_web_bridge_emits_multi_memory_intrinsics_and_hides_raw_page_export() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let c_source = emit_web_bridge_c(&model);
    assert!(c_source.contains("EMSCRIPTEN_KEEPALIVE uint32_t acacia_web_fixed_arena_read("));
    assert!(c_source.contains("EMSCRIPTEN_KEEPALIVE uint32_t acacia_web_fixed_arena_write("));
    assert!(!c_source.contains("acacia_script_fixed_arena_page_address("));

    let mut script = emit_web_bridge_js(&model);
    assert!(!script.contains("acacia_script_fixed_arena_page_address:"));
    script.push_str(include_str!("fixed_arena.mjs"));
    run_js_module(&script);
}
