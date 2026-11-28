use super::*;
use acacia_ui::script::{UiPresentationForwarder, UiPresentationProxy};
use acacia_ui_api as api;

#[test]
fn an_ordinary_session_frame_presents_before_the_fixture_lays_out() {
    let (mut app, thread, _) = service_fixture();
    let handle = thread.handle();
    let document = acacia_loader::Handle::new(acacia_core::AssetId::new());
    assert!(document.set_loading());
    assert!(document.set_loaded(load_document(
        "<html><body><label id=\"note\">authored</label></body></html>"
    )));
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas {
            document,
            mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 1,
            target_camera: None,
            world_placement: None,
            reference_resolution: [1280.0, 720.0],
            screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    app.world
        .resource_mut::<UiPresentationForwarder>()
        .present(canvas);
    run_until_idle(&mut app);
    let status = app
        .world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle("note")
        .unwrap();
    handle
        .with_services(move |_| {
            let mut writer =
                api::UiMessageWriter::new(api::UiMessageRootKind::PresentationCommands);
            let text = writer.push_str("ordinary session delivery").unwrap();
            let commands = writer
                .push_list(&[api::UiPresentationCommand::new(
                    api::UiPresentationCommandData::TrySet(api::UiCommandTargetValue {
                        command: api::UiCommandId::new(1),
                        element: status,
                        property: api::UiPropertyId::TEXT,
                        value: api::UiPropertyValue::new(api::UiPropertyValueData::String(text)),
                    }),
                )])
                .unwrap();
            let batch = writer
                .finish(&api::UiPresentationCommands {
                    producing_frame: 0,
                    commands,
                })
                .unwrap();
            UiPresentationProxy::bound()
                .unwrap()
                .execute(&batch)
                .unwrap();
        })
        .unwrap();
    // Run one session tick, then park until the test ends. The barrier runs
    // after that tick, so the ordinary frame is ready before the UI wakes.
    handle.run_frames(
        std::time::Duration::from_secs(3600),
        std::task::Waker::noop().clone(),
    );
    handle.with_services(|_| ()).unwrap();
    host_frame(&mut app);
    assert_eq!(
        acacia_ui_mount::presentation_text(
            app.world.resource::<UiDocumentStore>().get(canvas).unwrap(),
            status,
        )
        .as_deref(),
        Ok("ordinary session delivery")
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
