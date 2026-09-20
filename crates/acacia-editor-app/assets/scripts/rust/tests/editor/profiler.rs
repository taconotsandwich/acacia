use super::activity::{rows, show, source};
use super::*;
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    render_coordinator::{tick::ProfilerPanelUpdate, VisibleRenderers},
    viewport_contract::ViewportRenderer,
};
use acacia_editor_ui::{
    platform::{EditorPlatform, PlatformRequest},
    profiler::EditorProfiler,
};
use acacia_profiler::{
    FrameDetail, FrameSummary, PhaseTimings, ProfilerSnapshot, SpanRecord, SystemTiming,
};

#[test]
fn captured_frames_update_without_session_changes_and_keep_selection_identity() {
    let thread = SessionThread::spawn_services(|| {
        let (_, session) = empty_editor().map_err(|error| error.to_string())?;
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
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
    let (mut app, thread, canvas) = fixture_from(thread);
    show(&mut app, "profiler");
    let frame = u64::MAX - 1;
    let version = thread.handle().version();
    app.world
        .resource_mut::<EditorProfiler>()
        .receive(ProfilerPanelUpdate {
            enabled: true,
            follow_live: true,
            snapshot: ProfilerSnapshot {
                summaries: vec![FrameSummary {
                    frame_number: frame,
                    total_us: 20_000.0,
                }],
                selected_detail: Some(FrameDetail {
                    frame_number: frame,
                    total_us: 20_000.0,
                    phases: PhaseTimings::default(),
                    systems: vec![SystemTiming {
                        name: "render".into(),
                        phase: "Render".into(),
                        duration_us: 1_000.0,
                        thread_index: 0,
                    }],
                    spans: vec![SpanRecord {
                        name: "nested work".into(),
                        depth: 2,
                        start_us: 0.0,
                        duration_us: 10.0,
                        thread_id: 0,
                    }],
                    gpu_passes: vec![],
                }),
            },
        });
    settle(&mut app);
    settle(&mut app);
    assert_eq!(thread.handle().version(), version);
    assert_eq!(rows(&app, canvas, "profiler-frames").len(), 1);
    assert_eq!(rows(&app, canvas, "profiler-phases").len(), 7);
    assert_eq!(rows(&app, canvas, "profiler-systems").len(), 1);
    assert_eq!(rows(&app, canvas, "profiler-spans").len(), 1);
    let click = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let status = document.element_handle("profiler-status").unwrap();
        assert!(acacia_ui::presentation_text(document, status)
            .unwrap()
            .contains(&frame.to_string()));
        let chart = document.element_handle("profiler-frames").unwrap();
        let key = acacia_ui::UiSelectionKey::Text(frame.to_string());
        let bar = document
            .collection_item_handle(chart, &key, "profiler-bar")
            .unwrap();
        assert_eq!(
            acacia_ui::presentation_element_rect(&app.world, document, bar)
                .unwrap()
                .height
                .get(),
            50.0
        );
        let button = document
            .collection_item_handle(chart, &key, "profiler-frame")
            .unwrap();
        let rect = acacia_ui::presentation_element_rect(&app.world, document, button).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(&mut app, click);
    let selected = thread
        .handle()
        .read()
        .snapshot
        .presentation
        .profiler
        .clone();
    assert_eq!(selected.selected, Some(frame));
    assert!(!selected.follow_live);
    let export = source(&app, canvas, "profiler-export");
    finish_field(
        &mut app,
        canvas,
        export,
        acacia_ui_api::UiActionKind::Command,
    );
    assert!(matches!(
        app.world.resource::<EditorPlatform>().requests.as_slice(),
        [PlatformRequest::ExportTrace]
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
