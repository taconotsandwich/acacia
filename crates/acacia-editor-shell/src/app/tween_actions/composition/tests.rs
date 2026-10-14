use super::*;
use slint::Model;
use std::cell::RefCell;

type SoftwareWindows =
    Rc<RefCell<Vec<Rc<slint::platform::software_renderer::MinimalSoftwareWindow>>>>;
struct SoftwarePlatform(SoftwareWindows);
impl slint::platform::Platform for SoftwarePlatform {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        self.0.borrow_mut().push(window.clone());
        Ok(window)
    }
}

#[test]
fn generated_callbacks_compose_imported_assets_and_reject_stale_selections() {
    let windows = SoftwareWindows::default();
    slint::platform::set_platform(Box::new(SoftwarePlatform(windows.clone()))).unwrap();
    let ui = MainWindow::new().unwrap();
    let floating = crate::FloatingPanelWindow::new().unwrap();
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(temp.path()).unwrap();
    let (result, path) = session.create_tween("Move");
    assert!(result.is_success(), "{}", result.message);
    let path = path.unwrap();
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&asset_id).is_success());
    let session = Rc::new(RefCell::new(session));
    let result = Rc::new(RefCell::new(None));
    for surface in [
        ActionSurface::main(&ui),
        ActionSurface::floating(&floating, &ui),
    ] {
        let session = session.clone();
        let result = result.clone();
        install(surface, move |_, command| {
            result.replace(Some(apply(&mut session.borrow_mut(), command)));
        });
    }
    let thumbs = crate::thumbnails::ThumbnailCache::new();
    let refresh = || {
        let snapshot = session.borrow().snapshot();
        crate::dock::sinks::sync_all(&ui, &snapshot, &thumbs);
        crate::dock::sinks::sync_all(&floating, &snapshot, &thumbs);
    };
    refresh();
    let timeline = ui.global::<crate::TimelineContract>();
    let other = floating.global::<crate::TimelineContract>();
    assert!(timeline.get_timeline_is_tween());
    let initial = timeline.get_timeline_revision();
    timeline.invoke_tween_add_clip(
        initial.clone(),
        "Sequence #0".into(),
        "Float".into(),
        "Append".into(),
        "0".into(),
    );
    assert!(result.borrow().as_ref().unwrap().is_success());
    refresh();
    assert_eq!(timeline.get_timeline_clip_rows().row_count(), 1);
    assert_eq!(other.get_timeline_clip_rows().row_count(), 1);
    other.invoke_tween_add_clip(
        other.get_timeline_revision(),
        "Sequence #0".into(),
        "Delay".into(),
        "Append".into(),
        "0".into(),
    );
    assert!(result.borrow().as_ref().unwrap().is_success());
    refresh();
    let bytes = std::fs::read(temp.path().join(&path)).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["nodes"][2]["at"], 1.);
    timeline.invoke_tween_remove_clip(initial, "Float #1".into());
    assert_eq!(
        result.borrow().as_ref().unwrap().status,
        acacia_editor::session::EditorCommandStatus::NoOp
    );
    assert_eq!(std::fs::read(temp.path().join(&path)).unwrap(), bytes);
    timeline.set_timeline_selected_clip_id("Delay #2".into());
    timeline.invoke_tween_move_clip(
        timeline.get_timeline_revision(),
        "Sequence #0".into(),
        "Delay #2".into(),
        2.,
    );
    assert!(result.borrow().as_ref().unwrap().is_success());
    refresh();
    assert!(timeline.get_timeline_selected_clip_id().is_empty());
    assert_eq!(
        timeline
            .get_timeline_clip_rows()
            .row_data(1)
            .unwrap()
            .start_s,
        2.
    );
    other.invoke_tween_remove_clip(other.get_timeline_revision(), "Float #1".into());
    assert!(result.borrow().as_ref().unwrap().is_success());
    refresh();
    assert_eq!(timeline.get_timeline_clip_rows().row_count(), 1);
    assert!(session.borrow_mut().undo().is_success());
    refresh();
    assert_eq!(timeline.get_timeline_clip_rows().row_count(), 2);
    if let Ok(path) = std::env::var("ACACIA_TWEEN_SCREENSHOT") {
        floating.set_panel_id("timeline".into());
        floating.set_panel_known(true);
        floating.set_panel_title("Tween composition".into());
        floating.show().unwrap();
        let window = windows.borrow().last().unwrap().clone();
        window.set_size(slint::PhysicalSize::new(900, 480));
        slint::platform::update_timers_and_animations();
        let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(900, 480);
        window.draw_if_needed(|renderer| {
            renderer.render(buffer.make_mut_slice(), 900);
        });
        image::save_buffer(path, buffer.as_bytes(), 900, 480, image::ColorType::Rgb8).unwrap();
    }
}
