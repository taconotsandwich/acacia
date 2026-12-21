use super::*;
use acacia_ui_api as api;
use acacia_ui_script::{UIPresentationForwarder, UIPresentationProxy};

#[test]
fn an_ordinary_session_frame_presents_before_the_fixture_lays_out() {
    let (mut app, thread, _) = service_fixture();
    let handle = thread.handle();
    let document = acacia_loader::Handle::new(acacia_core::AssetId::new());
    assert!(document.set_loading());
    assert!(document.set_loaded(load_document(
        "<!DOCTYPE html><html><body><label id=\"note\">authored</label></body></html>"
    )));
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas {
            document_id: document,
            mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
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
            clock: None,
        },
    );
    app.world.resource_mut::<UIPresentationForwarder>().present(canvas);
    run_until_idle(&mut app);
    let status = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(&app.world, "note")
        .unwrap();
    handle
        .with_services(move |_| {
            let mut writer = api::UIMessageWriter::new(api::UIMessageRootKind::PresentationCommands);
            let text = writer.push_str("ordinary session delivery").unwrap();
            let commands = writer
                .push_list(&[api::UIPresentationCommand::new(
                    api::UIPresentationCommandData::WriteControlProperty(api::UICommandTargetValue {
                        command: api::UICommandId::new(1),
                        element: acacia_events::entity_to_u64(status),
                        property: api::UIPropertyId::TEXT,
                        value: api::UIPropertyValue::new(api::UIPropertyValueData::String(text)),
                    }),
                )])
                .unwrap();
            let batch = writer
                .finish(&api::UIPresentationCommands {
                    producing_frame: 0,
                    commands,
                })
                .unwrap();
            UIPresentationProxy::bound().unwrap().execute(&batch).unwrap();
        })
        .unwrap();
    // Run one session tick, then park until the test ends. The barrier runs
    // after that tick, so the ordinary frame is ready before the UI wakes.
    handle.run_frames(std::time::Duration::from_secs(3600), std::task::Waker::noop().clone());
    handle.with_services(|_| ()).unwrap();
    host_frame(&mut app);
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            app.world.resource::<UIDocumentStore>().get(canvas).unwrap(),
            status,
        )
        .as_deref(),
        Ok("ordinary session delivery")
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
