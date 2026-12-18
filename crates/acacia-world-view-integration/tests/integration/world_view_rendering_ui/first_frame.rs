use acacia_core::AssetId;
use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::ASSET_PREVIEW;
use acacia_editor::state::AssetEntry;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_rendering_editor::viewport::test_support::first_frame::asset_preview_render;
use acacia_rendering_editor::viewport::test_support::first_frame::session_selecting;
use acacia_rendering_editor::viewport::test_support::first_frame::tick;
use acacia_rendering_editor::viewport::test_support::import_catalog::publish;

#[test]
fn a_ui_document_asset_preview_draws_at_its_own_size_before_it_is_measured() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let markup = "<!DOCTYPE html><html><body><div>ready</div></body></html>";
    let document_id = AssetId::new();
    publish::<acacia_ui_core::CompiledUIDocument>(
        project.path(),
        document_id,
        &acacia_editor_test_support::ui_documents::compiled_bytes(markup),
    );
    std::fs::create_dir_all(project.path().join("assets/ui")).unwrap();
    std::fs::write(project.path().join("assets/ui/hud.html"), markup).unwrap();
    let mut session = session_selecting(
        project.path(),
        AssetEntry::new(
            document_id.to_string(),
            "hud",
            "acacia.uicore.compileduidocument",
            "assets/ui/hud.html",
        ),
    );
    let Some((render, _)) = asset_preview_render(project.path()) else {
        return;
    };
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);

    let update = tick(&render, &mut session, &dock, None, None);
    assert_eq!(update.surfaces.asset_preview_error, None);
    let frame = update
        .surfaces
        .asset_preview_frame
        .expect("a UIDocument preview renders at its own size");
    let size = (frame.width, frame.height);
    assert_eq!(frame.kind, ViewportSurfaceKind::RuntimeGameView);
    assert_ne!(size, (1, 1));
    assert_eq!(render.asset_preview_size(), size);
    render.shutdown();
}
