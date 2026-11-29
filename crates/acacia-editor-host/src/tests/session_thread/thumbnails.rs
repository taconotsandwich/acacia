use super::*;
use crate::session_thread::{AssetThumbnails, WantedThumbnails};
use crate::{editor_services::EditorServiceInputs, test_support::world_view::TestWorldView};
use acacia_editor::session::EditorCommandResult;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// What a live session on the project at `root`, with the declared `tool`,
/// makes of its icon `path` when asked for it twice.
fn declared_tool_icon(
    root: &std::path::Path,
    tool: acacia_editor::state::ToolEntry,
    path: &str,
) -> [Arc<image::RgbaImage>; 2] {
    crate::initialize_editor_registry();
    let project = root.display().to_string();
    let mut editor = acacia_editor::state::EditorState::default();
    editor.set_project("Icons", &project, "Loaded");
    editor.replace_declared_tools(vec![tool]);
    let session = EditorSession::from_state(editor);
    let snapshot = session.snapshot();
    assert!(snapshot.assets.is_empty());
    let services = crate::editor_services::fixture::services_for_session(session);
    let state = SessionState::live(
        Rc::try_unwrap(services).unwrap_or_else(|_| panic!("services are shared")),
    );
    let wanted = wanted(&[(&project, &[path])]);
    let key = (project, path.to_owned());
    [(); 2].map(|()| {
        state
            .thumbnails(&wanted, &snapshot)
            .get(&key)
            .expect("the declared icon was decoded")
            .clone()
    })
}

#[test]
fn declared_tool_icons_decode_before_asset_registration() {
    let temp = tempfile::tempdir().unwrap();
    let path = "assets/icon.png";
    std::fs::create_dir_all(temp.path().join("assets")).unwrap();
    let pixels = image::RgbaImage::from_pixel(64, 64, image::Rgba([19, 37, 83, 255]));
    pixels.save(temp.path().join(path)).unwrap();
    let tool = acacia_editor::state::ToolEntry::declared("paint", "Paint", path, 0);
    let [image, again] = declared_tool_icon(temp.path(), tool, path);
    assert_eq!(image.as_raw(), pixels.as_raw());
    assert!(Arc::ptr_eq(&image, &again));
}

#[test]
fn embedded_tool_icons_decode_from_the_editor_binary() {
    let temp = tempfile::tempdir().unwrap();
    let path = "package://fixture-package/icons/stamp.png";
    let pixels = image::RgbaImage::from_pixel(64, 64, image::Rgba([83, 37, 19, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let bytes: &'static [u8] = png.into_inner().leak();
    let mut tool = acacia_editor::state::ToolEntry::declared("stamp", "Stamp", path, 0);
    tool.icon = acacia_editor::state::ToolIcon::Embedded {
        path: path.into(),
        bytes,
    };
    let [image, again] = declared_tool_icon(temp.path(), tool, path);
    assert_eq!(image.as_raw(), pixels.as_raw());
    assert!(Arc::ptr_eq(&image, &again));
}

/// A live session on a project with the image assets `first` (red, 200 by
/// 100) and `second` (blue), its project path and their ids. It ticks, so it
/// makes the thumbnails it is asked for.
fn image_project(temp: &tempfile::TempDir) -> (SessionThread, String, [String; 2]) {
    crate::initialize_editor_registry();
    let root = temp.path().join("thumbnails");
    let recents = temp.path().join("recent-projects.toml");
    EditorSession::create_project(&root, None).unwrap();
    for (name, size, color) in [
        ("first", (200, 100), [240, 40, 20, 255]),
        ("second", (64, 64), [20, 40, 240, 255]),
    ] {
        image::RgbaImage::from_pixel(size.0, size.1, image::Rgba(color))
            .save(root.join(format!("assets/{name}.png")))
            .unwrap();
    }
    let thread = SessionThread::spawn_services(move || {
        let (session, _) = EditorSession::open_project(&root).unwrap();
        let mut session = session.with_launcher(LauncherService::with_recents_path(recents));
        for name in ["first", "second"] {
            assert!(
                session
                    .register_asset(&format!("assets/{name}.png"))
                    .is_success()
            );
        }
        assert!(session.refresh_assets().is_success());
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
                thumbnails: Box::new(TestWorldView::new(1, 1)),
            }),
            logs,
        })
    })
    .unwrap();
    let handle = thread.handle();
    handle.run_frames(Duration::from_millis(2), std::task::Waker::noop().clone());
    let snapshot = handle.read().snapshot;
    let id = |name: &str| {
        let path = format!("assets/{name}.png");
        snapshot
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone()
    };
    let ids = [id("first"), id("second")];
    (thread, snapshot.project_path.clone(), ids)
}

fn wanted(wanted: &[(&str, &[&str])]) -> WantedThumbnails {
    wanted
        .iter()
        .map(|(project, assets)| {
            let assets = assets.iter().map(|asset| asset.to_string()).collect();
            (project.to_string(), assets)
        })
        .collect()
}

/// Ask for `wanted` until what the session made of it passes `done`.
fn made(
    handle: &SessionHandle,
    wanted: &WantedThumbnails,
    done: impl Fn(&AssetThumbnails) -> bool,
) -> Arc<AssetThumbnails> {
    let started = std::time::Instant::now();
    loop {
        let made = handle.thumbnails(wanted);
        if done(&made) {
            return made;
        }
        assert!(
            started.elapsed() < HANDOFF_TIMEOUT,
            "the session never made the thumbnails"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn thumbnails_reuse_the_host_cache_and_reject_stale_projects() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, project, [first, second]) = image_project(&temp);
    let handle = thread.handle();
    let key = |asset: &str| (project.clone(), asset.to_owned());

    let made_first = made(
        &handle,
        &wanted(&[
            (project.as_str(), &[first.as_str(), "missing-asset"]),
            ("another-project", &[first.as_str()]),
        ]),
        |made| made.contains_key(&key(&first)),
    );
    assert_eq!(made_first.len(), 1, "{:?}", made_first.keys());
    let image = made_first[&key(&first)].clone();
    assert_eq!(image.dimensions(), (64, 32));
    assert_eq!(image.get_pixel(0, 0).0, [240, 40, 20, 255]);

    let both = wanted(&[(project.as_str(), &[first.as_str(), second.as_str()])]);
    let both = made(&handle, &both, |made| made.contains_key(&key(&second)));
    assert!(
        Arc::ptr_eq(&both[&key(&first)], &image),
        "the image was decoded again"
    );

    let rendered_asset = handle
        .read()
        .snapshot
        .assets
        .iter()
        .find(|asset| asset.id == first)
        .unwrap()
        .clone();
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
    let only_first = wanted(&[(project.as_str(), &[first.as_str()])]);
    let rendered = made(&handle, &only_first, |made| {
        !made.contains_key(&key(&second))
    });
    assert_eq!(rendered[&key(&first)].get_pixel(0, 0).0, [0, 255, 0, 255]);
    thread.stop().unwrap();
}

/// A long job, such as an import, holds the session thread. A frame that asks
/// for thumbnails meanwhile gets the ones already made without waiting, and
/// the newly wanted ones are made once the job ran.
#[test]
fn thumbnails_answer_while_the_session_thread_is_busy() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, project, [first, second]) = image_project(&temp);
    let handle = thread.handle();
    let key = |asset: &str| (project.clone(), asset.to_owned());
    let only_first = wanted(&[(project.as_str(), &[first.as_str()])]);
    let made_first = made(&handle, &only_first, |made| made.contains_key(&key(&first)));
    let (release, held) = mpsc::channel::<()>();
    let (entered, busy) = mpsc::channel();
    handle.submit(move |_| {
        entered.send(()).unwrap();
        let _ = held.recv();
        EditorCommandResult::no_op("Held.", "assets", Vec::new())
    });
    busy.recv().unwrap();
    // An ask that waited for the session would wait for this release.
    let waited = Arc::new(AtomicBool::new(false));
    let (stop, stopped) = mpsc::channel::<()>();
    let watchdog = {
        let waited = waited.clone();
        std::thread::spawn(move || {
            if stopped.recv_timeout(Duration::from_secs(10)).is_err() {
                waited.store(true, Ordering::SeqCst);
            }
            let _ = release.send(());
        })
    };

    let both = wanted(&[(project.as_str(), &[first.as_str(), second.as_str()])]);
    let asked = handle.thumbnails(&both);
    let held_ask = waited.load(Ordering::SeqCst);
    let _ = stop.send(());
    watchdog.join().unwrap();
    assert!(!held_ask, "the ask waited for the busy session thread");
    assert!(Arc::ptr_eq(&asked[&key(&first)], &made_first[&key(&first)]));

    made(&handle, &both, |made| made.contains_key(&key(&second)));
    thread.stop().unwrap();
}

/// No renderer draws an image asset: the Asset Preview shows the image
/// decoded from its file, at its own size.
#[test]
fn a_selected_image_asset_reaches_the_asset_preview_as_its_image() {
    crate::initialize_editor_registry();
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
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
                thumbnails: Box::new(TestWorldView::new(1, 1)),
            }),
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
