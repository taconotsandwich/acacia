#[test]
fn managed_audio_registration_copies_metadata_without_foreign_function_indices() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut model = ApiModel::load_workspace(&root).unwrap();
    let mut foreign = model
        .functions
        .iter()
        .find(|func| func.name == "acacia_audio_processor_register_effect")
        .unwrap()
        .clone();
    foreign.name = "foreign_processor_register".into();
    model.functions.push(foreign);
    let mut script = emit_web_bridge_js(&model);
    script.push_str(include_str!("audio_processors.mjs"));
    run_js_module(&script);
}
