use super::*;
use acacia_editor::session::{EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobStatus, RunJobSnapshot};
use acacia_editor::state::ConsoleEntry;
use acacia_ui_api::{
    UIActionPayload, UIActionPayloadData, UICollectionId, UIEventId, UIEventKey, UIEventPhase, UIPropertyId, UIValue,
};

#[path = "activity/follow.rs"]
mod follow;

pub(super) fn show(app: &mut App, panel: &str) {
    select(app, panel);
    run_until_idle(app);
}

/// Selects the tab `panel` for the next frame to lay out.
fn select(app: &mut App, panel: &str) {
    let dock = app.world.resource_mut::<acacia_editor_ui::dock::EditorDock>();
    let frame = dock.frames.get_mut(&0).unwrap();
    let leaf = frame
        .leaves
        .iter_mut()
        .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel))
        .unwrap();
    leaf.selected_panel = panel.to_owned();
}

pub(super) fn source(app: &App, canvas: acacia_core::Entity, id: &str) -> acacia_ui_mount::UIActionSource {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    acacia_ui_mount::UIActionSource::new(
        &app.world,
        document,
        document
            .resolve(&app.world, document.element_handle(&app.world, id).unwrap())
            .unwrap(),
    )
}

pub(super) fn rows(app: &App, canvas: acacia_core::Entity, name: &str) -> Vec<acacia_ui_mount::UICollectionRecord> {
    let store = app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_collection(store.get(canvas).unwrap(), UICollectionId::from_name(name)).unwrap()
}

fn run_job(id: &str, label: &str, status: EditorJobStatus, progress_percent: u8) -> RunJobSnapshot {
    RunJobSnapshot {
        id: id.into(),
        label: label.into(),
        status,
        progress_percent,
        message: String::new(),
        queued_at_ms: 1,
        started_at_ms: Some(1),
        duration_ms: None,
    }
}

/// The element `local` of the Tasks panel's row for the run job `id`.
fn task_source(app: &App, canvas: acacia_core::Entity, id: &str, local: &str) -> acacia_ui_mount::UIActionSource {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let element = document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "tasks").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(id.into()),
            local,
        )
        .unwrap();
    acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, element).unwrap())
}

fn scroll(app: &App, canvas: acacia_core::Entity) -> (f32, f32) {
    let element = source(app, canvas, "logs").node;
    let store = app.world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let offset = acacia_ui_mount::dom::ops::scroll_offset(&app.world, state, element).unwrap();
    let extent = acacia_ui_mount::dom::ops::scroll_extent(&app.world, state, element).unwrap();
    (offset[1], extent[1])
}

#[test]
fn log_follow_preserves_reader_position_and_console_drafts() {
    let (mut app, thread, canvas) = fixture();
    show(&mut app, "log");
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            for index in 0..80 {
                session.push_console_entry(ConsoleEntry::info(format!("Entry {index}"), "test"));
            }
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(rows(&app, canvas, "logs").len(), 80);
    let (position, extent) = scroll(&app, canvas);
    assert!(extent > 0.0);
    assert_eq!(position, extent);
    let input = source(&app, canvas, "console-command");
    acacia_ui_mount::engine::document_from_world(&mut app.world, canvas)
        .get_element(input.node)
        .unwrap()
        .focus()
        .unwrap();
    run_until_idle(&mut app);
    type_field(&mut app, canvas, &input, "help");
    let logs = source(&app, canvas, "logs");
    acacia_ui_mount::engine::document_from_world(&mut app.world, canvas)
        .get_element(logs.node)
        .unwrap()
        .set_scroll_offset([0.0, 100.0].into())
        .unwrap();
    run_until_idle(&mut app);
    thread
        .handle()
        .with_session(|session| session.push_console_entry(ConsoleEntry::info("New entry", "test")))
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(scroll(&app, canvas).0, 100.0);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(&app.world, document, input.node).unwrap(),
        "help"
    );
    assert_eq!(
        document.focused_node,
        Some(document.resolve(&app.world, input.node).unwrap())
    );
    drop(store);
    finish_field(
        &mut app,
        canvas,
        input.clone(),
        UIEventId::Submit.at(UIEventPhase::Cancel),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            app.world.resource::<UIDocumentStore>().get(canvas).unwrap(),
            input.node
        )
        .unwrap(),
        ""
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn activity_rows_filter_logs_and_clear_only_finished_jobs() {
    let (mut app, thread, canvas) = fixture();
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::info("Info message", "test"));
            session.push_console_entry(ConsoleEntry::error("Failure details", "runtime"));
            session.add_run_job(run_job("session:1", "Building", EditorJobStatus::Running, 40));
            session.add_run_job(run_job("session:2", "Import", EditorJobStatus::Succeeded, 100));
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(rows(&app, canvas, "tasks").len(), 2);
    assert_eq!(rows(&app, canvas, "debugger").len(), 3);
    show(&mut app, "log");
    let toggle = source(&app, canvas, "log-info");
    {
        let store = app.world.resources().borrow::<UIDocumentStore>().unwrap();
        let document = store.get(canvas).unwrap();
        let mut queue = app
            .world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        queue.begin_frame();
        let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(stream.push_mounted(
            &app.world,
            document,
            canvas,
            toggle,
            0,
            UIEventKey::change(UIPropertyId::VALUE),
            acacia_ui_api::UIActionModifiers::EMPTY,
            UIActionPayload::new(UIActionPayloadData::Value(UIValue::Boolean(false)))
        ));
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(&mut app);
    assert_eq!(rows(&app, canvas, "logs").len(), 1);
    assert!(!thread.handle().read().snapshot.log_panel.options.show_info);
    show(&mut app, "tasks");
    let clear = source(&app, canvas, "tasks-clear");
    finish_field(&mut app, canvas, clear, UIEventId::Command.at(UIEventPhase::End));
    let tasks = rows(&app, canvas, "tasks");
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].key, acacia_ui_mount::UISelectionKey::Text("session:1".into()));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A task's cancel button asks the run job its row shows to stop, and no other.
#[test]
fn a_task_s_cancel_button_cancels_its_run_job() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "tasks");
    thread
        .handle()
        .with_session(|session| {
            for label in ["First import", "Second import"] {
                let job = session.enqueue_job_request(
                    EditorJobRequest::new(EditorJobKind::ImportAssets, label)
                        .with_operation(EditorJobOperation::Background),
                );
                session.start_job(job);
            }
        })
        .unwrap();
    run_until_idle(&mut app);
    let handle = thread.handle();
    let asked_to_stop = |id: &str| {
        let request = acacia_editor_protocol::agentic::request("observe", serde_json::json!({"jobId":id})).unwrap();
        let observed = serde_json::to_value(handle.dispatch(request).value).unwrap();
        observed["job"]["cancellationRequested"].clone()
    };
    let tasks = handle.read().snapshot.run_jobs.clone();
    let labels: Vec<_> = tasks.iter().map(|task| task.label.as_str()).collect();
    assert_eq!(labels, ["First import", "Second import"]);
    assert_eq!(asked_to_stop(&tasks[1].id), false);
    let cancel = task_source(&app, canvas, &tasks[1].id, "task-cancel");
    finish_field(&mut app, canvas, cancel, UIEventId::Command.at(UIEventPhase::End));
    assert_eq!(asked_to_stop(&tasks[1].id), true);
    assert_eq!(asked_to_stop(&tasks[0].id), false);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A log row paints the hover fill while the pointer rests on one of its
/// labels, because `:hover` holds on the row through its children.
#[test]
fn a_log_row_takes_the_hover_fill_under_the_pointer() {
    let (mut app, thread, canvas) = fixture();
    show(&mut app, "log");
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::info("Entry", "test"));
            // The log selects its newest entry, which leaves the first row to take the hover.
            session.push_console_entry(ConsoleEntry::info("Newest", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let logs = source(&app, canvas, "logs").node;
    let rect = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, logs).unwrap()
    };
    pointer_frame(&mut app, [rect.x + 20.0, rect.y + 12.0], false);
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let on = document.hovered_node.expect("the pointer rests on the log");
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let view = views.tree(document);
    let row = std::iter::successors(Some(on), |&node| view.parent(node))
        .find(|&node| view.classes(node).iter().any(|class| class == "log-row"))
        .expect("the pointer rests on a log row");
    assert_ne!(on, row, "the pointer rests on one of the row's labels");
    let fill = view.style(row).background_color;
    let fill = [fill.r, fill.g, fill.b, fill.a];
    let hover = acacia_editor_theme::HOVER_BG;
    let expected = [
        f32::from(hover.red) / 255.0,
        f32::from(hover.green) / 255.0,
        f32::from(hover.blue) / 255.0,
        f32::from(hover.alpha) / 255.0,
    ];
    assert!(
        fill.iter()
            .zip(expected)
            .all(|(channel, expected)| (channel - expected).abs() < 0.002),
        "expected the --bg-hover fill #{:02x}{:02x}{:02x}, got {fill:?}",
        hover.red,
        hover.green,
        hover.blue
    );
    drop(views);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The Log tab gives its command field the keyboard each time it is shown, as
/// Slint's field takes focus when the tab builds it.
#[test]
fn showing_the_log_focuses_its_command_field() {
    let (mut app, thread, canvas) = fixture();
    let focused = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        let input = document.element_handle(&app.world, "console-command").unwrap();
        document.focused_node == Some(document.resolve(&app.world, input).unwrap())
    };
    assert!(!focused(&app));
    show(&mut app, "log");
    assert!(focused(&app));
    show(&mut app, "assets");
    let editor = source(&app, canvas, "editor").node;
    acacia_ui_mount::engine::document_from_world(&mut app.world, canvas)
        .get_element(editor)
        .unwrap()
        .focus()
        .unwrap();
    run_until_idle(&mut app);
    assert!(!focused(&app));
    show(&mut app, "log");
    assert!(focused(&app));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A running task's bar fills its share of the 60 pixel track, as Slint's
/// task row draws the job's percent.
#[test]
fn a_running_task_fills_its_share_of_the_track() {
    let (mut app, thread, canvas) = fixture();
    thread
        .handle()
        .with_session(|session| session.add_run_job(run_job("session:1", "Building", EditorJobStatus::Running, 40)))
        .unwrap();
    show(&mut app, "tasks");
    run_until_idle(&mut app);
    let node = task_source(&app, canvas, "session:1", "task-progress").node;
    let (track, fill) = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        let rect = document.layout_rect(&app.world, node).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        let parts =
            acacia_ui_mount::systems::controls::control_part_boxes(views.tree(document), node, &rect, &rect, 1.0);
        assert_eq!(parts.len(), 1, "progress paints fill part");
        (rect, parts[0].layout)
    };
    assert_eq!(track.width, 60.0);
    assert_eq!(track.height, 4.0);
    assert_eq!(fill.width, 24.0);
    assert_eq!([fill.x, fill.y], [track.x, track.y]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Whether the log row `key` paints its selection fill.
fn lit(app: &App, canvas: acacia_core::Entity, key: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let row = document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "logs").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            "log-row",
        )
        .unwrap();
    document
        .style(&app.world, document.resolve(&app.world, row).unwrap())
        .background_color
        .a
        > 0.0
}

/// The entry the log selects on its own, its newest at first and the one
/// left after a clear, is lit, as Slint's list paints the row its
/// `selected-index` names however it came to name it.
#[test]
fn the_entry_the_log_selects_on_its_own_is_lit() {
    let (mut app, thread, canvas) = fixture();
    show(&mut app, "log");
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::info("First", "test"));
            session.push_console_entry(ConsoleEntry::warn("Second", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert!(!lit(&app, canvas, "0"));
    assert!(lit(&app, canvas, "1"), "the newest entry is selected and lit");
    let clear = source(&app, canvas, "log-clear");
    finish_field(&mut app, canvas, clear, UIEventId::Command.at(UIEventPhase::End));
    thread
        .handle()
        .with_session(|session| {
            session.push_console_entry(ConsoleEntry::warn("After", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let selected = thread.handle().read().snapshot.log_panel.selected.clone();
    assert_eq!(selected.map(|row| row.summary).as_deref(), Some("After"));
    assert!(lit(&app, canvas, "0"), "the entry left after a clear is lit");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn input_debugger_panel_mounts_with_its_stopped_state() {
    let (mut app, thread, canvas) = fixture();
    show(&mut app, "input-debugger");
    let panel = source(&app, canvas, "input-debugger-panel");
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    assert!(!acacia_ui_mount::presentation_hidden(&app.world, document, panel.node).unwrap());
    drop(store);
    assert!(rows(&app, canvas, "input-debugger").is_empty());
    assert!(rows(&app, canvas, "input-trace").is_empty());
    let pause = source(&app, canvas, "input-trace-pause");
    finish_field(&mut app, canvas, pause, UIEventId::Command.at(UIEventPhase::End));
    assert!(thread.handle().read().snapshot.play_input_trace_paused);
    let resume = source(&app, canvas, "input-trace-pause");
    finish_field(&mut app, canvas, resume, UIEventId::Command.at(UIEventPhase::End));
    assert!(!thread.handle().read().snapshot.play_input_trace_paused);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
