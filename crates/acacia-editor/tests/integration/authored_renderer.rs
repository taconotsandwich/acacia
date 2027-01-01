use acacia_binary::Table;
use acacia_render::config::compile_authored_renderer;

#[test]
fn editor_default_3d_renderer_document_compiles() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let mut state = acacia_editor::state::EditorState::default();
    let (_, service) = acacia_editor::project::create_project_into_state(&mut state, &project_dir, None).unwrap();

    let (_, (relative_path, _)) =
        acacia_editor::project::create_data_asset(&service, &mut state, "acacia.render.renderer3d", "DefaultRenderer")
            .unwrap();
    let source = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    let renderer: Table = toml::from_str(&source).unwrap();
    let features = acacia_render::config::RenderFeatureConstructorRegistry::new();
    let config = compile_authored_renderer(&renderer, &features, |reference| {
        Err(format!("default renderer unexpectedly references feature {reference}").into())
    })
    .expect("editor-authored default renderer compiles");

    assert_eq!(config.rendering_path, Some(0));
}
