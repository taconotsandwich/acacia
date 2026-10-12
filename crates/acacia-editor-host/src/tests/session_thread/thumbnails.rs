use super::*;
use crate::{
    editor_services::EditorServiceInputs, render_coordinator::VisibleRenderers,
    viewport_contract::ViewportRenderer,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn thumbnail_queries_reuse_the_host_cache_and_reject_stale_projects() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("thumbnails");
    EditorSession::create_project(&root, None).unwrap();
    let source = root.join("assets/preview.png");
    image::RgbaImage::from_pixel(200, 100, image::Rgba([240, 40, 20, 255]))
        .save(&source)
        .unwrap();
    let thread = SessionThread::spawn_services(move || {
        let (mut session, _) = EditorSession::open_project(&root).unwrap();
        assert!(session.register_asset("assets/preview.png").is_success());
        assert!(session.refresh_assets().is_success());
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: ViewportRenderer::new(1, 1),
                asset_preview: ViewportRenderer::new(1, 1),
                game_view: ViewportRenderer::new(1, 1),
            },
            thumbnail_renderer: ViewportRenderer::new(1, 1),
            logs,
        })
    })
    .unwrap();
    let handle = thread.handle();
    let project = handle.read().snapshot.project_path.clone();
    let asset = handle
        .read()
        .snapshot
        .assets
        .iter()
        .find(|asset| asset.path == "assets/preview.png")
        .unwrap()
        .clone();
    let version = handle.version();
    let first = handle.thumbnails(project.clone(), vec![asset.id.clone()]);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].image.dimensions(), (64, 32));
    assert_eq!(first[0].image.get_pixel(0, 0).0, [240, 40, 20, 255]);
    std::fs::remove_file(source).unwrap();
    let cached = handle.thumbnails(project.clone(), vec![asset.id.clone()]);
    assert!(Arc::ptr_eq(&first[0].image, &cached[0].image));
    assert_eq!(
        handle.version(),
        version,
        "reading thumbnails must not publish session edits"
    );
    assert!(handle
        .thumbnails("another-project".into(), vec![asset.id.clone()])
        .is_empty());
    assert!(handle
        .thumbnails(project.clone(), vec!["missing-asset".into()])
        .is_empty());
    let rendered_asset = asset.clone();
    handle.run_state(move |state| {
        let SessionState::Live { thumbnails, .. } = state else {
            panic!("live session")
        };
        thumbnails.insert_render(
            &rendered_asset.id,
            &rendered_asset.import_action_sha256,
            image::RgbaImage::from_pixel(64, 64, image::Rgba([0, 255, 0, 255])),
        );
        EditorHostResponse::success(None)
    });
    let rendered = handle.thumbnails(project.clone(), vec![asset.id.clone()]);
    assert!(!Arc::ptr_eq(&cached[0].image, &rendered[0].image));
    assert_eq!(rendered[0].image.get_pixel(0, 0).0, [0, 255, 0, 255]);
    thread.stop().unwrap();
    assert!(handle.thumbnails(project, vec![asset.id]).is_empty());
}

/// No renderer draws an image asset: the Asset Preview shows the image
/// decoded from its file, at its own size.
#[test]
fn a_selected_image_asset_reaches_the_asset_preview_as_its_image() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("preview");
    EditorSession::create_project(&root, None).unwrap();
    image::RgbaImage::from_pixel(200, 100, image::Rgba([240, 40, 20, 255]))
        .save(root.join("assets/preview.png"))
        .unwrap();
    let thread = SessionThread::spawn_services(move || {
        let (mut session, _) = EditorSession::open_project(&root).unwrap();
        assert!(session.register_asset("assets/preview.png").is_success());
        assert!(session.refresh_assets().is_success());
        let asset = session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/preview.png")
            .unwrap()
            .id
            .clone();
        assert!(session.select_asset(&asset).is_success());
        let mut dock = acacia_editor::dock::controller::DockState::new();
        dock.select_panel(acacia_editor::panels::ASSET_PREVIEW);
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Rc::default(),
            dock,
            renderers: VisibleRenderers {
                viewport: ViewportRenderer::new(1, 1),
                asset_preview: ViewportRenderer::new(1, 1),
                game_view: ViewportRenderer::new(1, 1),
            },
            thumbnail_renderer: ViewportRenderer::new(1, 1),
            logs,
        })
    })
    .unwrap();
    let handle = thread.handle();
    handle.run_frames(Duration::from_millis(2), std::task::Waker::noop().clone());
    let started = std::time::Instant::now();
    let image = loop {
        assert!(
            started.elapsed() < HANDOFF_TIMEOUT,
            "the Asset Preview never showed the image"
        );
        if let Some(AssetPreviewPicture::Image(image)) =
            handle.take_frame().and_then(|frame| frame.asset_preview)
        {
            break image;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(image.dimensions(), (200, 100));
    assert_eq!(image.get_pixel(0, 0).0, [240, 40, 20, 255]);
    thread.stop().unwrap();
}
