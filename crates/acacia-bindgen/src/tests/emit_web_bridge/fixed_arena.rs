#[test]
fn fixed_arena_web_bridge_emits_multi_memory_intrinsics_and_hides_raw_page_export() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let bridge = emit_web_bridge_rust(&model);
    assert!(
        bridge
            .rust_source
            .contains("pub extern \"C\" fn acacia_web_fixed_arena_read(")
    );
    assert!(
        bridge
            .rust_source
            .contains("pub extern \"C\" fn acacia_web_fixed_arena_write(")
    );
    assert!(bridge.js_library.contains("acacia_web_fixed_arena_js_read:"));
    assert!(bridge.js_library.contains("acacia_web_fixed_arena_js_write:"));
    assert!(
        !bridge
            .rust_source
            .contains("acacia_script_fixed_arena_page_address(")
    );

    let mut script = emit_web_bridge_js(&model);
    assert!(!script.contains("acacia_script_fixed_arena_page_address:"));
    script.push_str(include_str!("fixed_arena.mjs"));
    run_js_module(&script);
}
