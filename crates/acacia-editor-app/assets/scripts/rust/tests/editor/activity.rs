use super::*;
use acacia_editor::state::ConsoleEntry;
use acacia_ui::script::UiPresentationCommands;
use acacia_ui_api::{
    UiActionPayload, UiActionPayloadData, UiCollectionId, UiEventId, UiEventKey, UiEventPhase,
    UiPropertyId, UiValue,
};

#[path = "activity/follow.rs"]
mod follow;

pub(super) fn show(app: &mut App, panel: &str) {
    select(app, panel);
    run_until_idle(app);
}

/// Selects the tab `panel` for the next frame to lay out.
fn select(app: &mut App, panel: &str) {
    let dock = app
        .world
        .resource_mut::<acacia_editor_ui::dock::EditorDock>();
    let frame = dock.frames.get_mut(&0).unwrap();
    let leaf = frame
        .leaves
        .iter_mut()
        .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel))
        .unwrap();
    leaf.selected_panel = panel.to_owned();
}

pub(super) fn source(
    app: &App,
    canvas: acacia_core::Entity,
    id: &str,
) -> acacia_ui_mount::UiActionSource {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    acacia_ui_mount::UiActionSource::new(
        document,
        document
            .resolve(document.element_handle(id).unwrap())
            .unwrap(),
    )
}

pub(super) fn rows(
    app: &App,
    canvas: acacia_core::Entity,
    name: &str,
) -> Vec<acacia_ui_mount::UiCollectionRecord> {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_collection(
        store.get(canvas).unwrap(),
        UiCollectionId::from_name(name),
    )
    .unwrap()
}

fn scroll(app: &App, canvas: acacia_core::Entity) -> (f32, f32) {
    let element = source(app, canvas, "logs").element;
    let snapshot = app
        .world
        .resource::<acacia_ui::script::UiPresentationSnapshot>();
    let record = snapshot.element(element).unwrap();
    (record.scroll_y, record.scroll_extent_y.get())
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
    app.world
        .resource_mut::<UiPresentationCommands>()
        .focus(input.element);
    run_until_idle(&mut app);
    type_field(&mut app, canvas, &input, "help");
    let logs = source(&app, canvas, "logs");
    app.world
        .resource_mut::<UiPresentationCommands>()
        .set_scroll_offset(logs.element, [0.0, 100.0]);
    run_until_idle(&mut app);
    thread
        .handle()
        .with_session(|session| session.push_console_entry(ConsoleEntry::info("New entry", "test")))
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(scroll(&app, canvas).0, 100.0);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(document, input.element).unwrap(),
        "help"
    );
    assert_eq!(
        document.focused_node,
        Some(document.resolve(input.element).unwrap())
    );
    drop(store);
    finish_field(
        &mut app,
        canvas,
        input.clone(),
        UiEventId::Submit.at(UiEventPhase::Cancel),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(
            app.world.resource::<UiDocumentStore>().get(canvas).unwrap(),
            input.element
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
    let running = thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::info("Info message", "test"));
            session.push_console_entry(ConsoleEntry::error("Failure details", "runtime"));
            let running = session.enqueue_job(
                acacia_editor::session::EditorJobKind::BuildScripts,
                "Building",
            );
            session.start_job(running);
            session.update_job_progress(running, 40, "Compiling");
            let completed = session.enqueue_job(
                acacia_editor::session::EditorJobKind::ImportAssets,
                "Import",
            );
            session.start_job(completed);
            session.complete_job(completed, "Imported");
            running
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(rows(&app, canvas, "tasks").len(), 2);
    assert_eq!(rows(&app, canvas, "debugger").len(), 3);
    show(&mut app, "log");
    let toggle = source(&app, canvas, "log-info");
    let stream = app.world.resource_mut::<acacia_ui_mount::UiActionStream>();
    stream.begin_frame();
    assert!(stream.push(
        canvas,
        toggle,
        0,
        UiEventKey::change(UiPropertyId::VALUE),
        acacia_ui_api::UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Value(UiValue::boolean(false)))
    ));
    run_until_idle(&mut app);
    assert_eq!(rows(&app, canvas, "logs").len(), 1);
    assert!(!thread.handle().read().snapshot.log_panel.options.show_info);
    show(&mut app, "tasks");
    let clear = source(&app, canvas, "tasks-clear");
    finish_field(
        &mut app,
        canvas,
        clear,
        UiEventId::Command.at(UiEventPhase::End),
    );
    assert_eq!(rows(&app, canvas, "tasks").len(), 1);
    assert_eq!(thread.handle().read().snapshot.jobs[0].id, running);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A log row paints no fill under the pointer, even while the pointer rests on
/// one of its labels and `:hover` holds on the row, the way Slint's log row
/// paints only its selection.
#[test]
fn a_log_row_takes_no_fill_under_the_pointer() {
    let (mut app, thread, canvas) = fixture();
    show(&mut app, "log");
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::info("Entry", "test"));
            // The log selects its newest entry, which leaves the first unlit.
            session.push_console_entry(ConsoleEntry::info("Newest", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let logs = source(&app, canvas, "logs").element;
    let rect = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, logs).unwrap()
    };
    pointer_frame(&mut app, [rect.x + 20.0, rect.y + 12.0], false);
    run_until_idle(&mut app);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    let on = document.hovered_node.expect("the pointer rests on the log");
    let row = std::iter::successors(Some(on), |&node| document.view().parent(node))
        .find(|&node| {
            document
                .classes_at(node)
                .iter()
                .any(|class| class == "log-row")
        })
        .expect("the pointer rests on a log row");
    assert_ne!(on, row, "the pointer rests on one of the row's labels");
    assert_eq!(document.style(row).background_color.a, 0.0);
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
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let input = document.element_handle("console-command").unwrap();
        document.focused_node == Some(document.resolve(input).unwrap())
    };
    assert!(!focused(&app));
    show(&mut app, "log");
    assert!(focused(&app));
    show(&mut app, "assets");
    let editor = source(&app, canvas, "editor").element;
    app.world
        .resource_mut::<UiPresentationCommands>()
        .focus(editor);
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
    let running = thread
        .handle()
        .with_session(|session| {
            let running = session.enqueue_job(
                acacia_editor::session::EditorJobKind::BuildScripts,
                "Building",
            );
            session.start_job(running);
            session.update_job_progress(running, 40, "Compiling");
            running
        })
        .unwrap();
    show(&mut app, "tasks");
    run_until_idle(&mut app);
    let key = running.as_u64().to_string();
    let rect = |local: &str| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document
            .collection_item_handle(
                document.element_handle("tasks").unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(key.clone()),
                local,
            )
            .unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap()
    };
    let track = rect("task-track");
    let fill = rect("task-fill");
    assert_eq!(track.width.get(), 60.0);
    assert_eq!(track.height.get(), 4.0);
    assert_eq!(fill.width.get(), 24.0);
    assert_eq!([fill.x, fill.y], [track.x, track.y]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Whether the log row `key` paints its selection fill.
fn lit(app: &App, canvas: acacia_core::Entity, key: &str) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    let row = document
        .collection_item_handle(
            document.element_handle("logs").unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            "log-row",
        )
        .unwrap();
    document
        .style(document.resolve(row).unwrap())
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
    assert!(
        lit(&app, canvas, "1"),
        "the newest entry is selected and lit"
    );
    let clear = source(&app, canvas, "log-clear");
    finish_field(
        &mut app,
        canvas,
        clear,
        UiEventId::Command.at(UiEventPhase::End),
    );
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
    assert!(
        lit(&app, canvas, "0"),
        "the entry left after a clear is lit"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn input_debugger_panel_mounts_with_its_stopped_state() {
    let (mut app, thread, canvas) = fixture();
    show(&mut app, "input-debugger");
    let panel = source(&app, canvas, "input-debugger-panel");
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    assert!(acacia_ui_mount::presentation_visible(document, panel.element).unwrap());
    drop(store);
    assert!(rows(&app, canvas, "input-debugger").is_empty());
    assert!(rows(&app, canvas, "input-trace").is_empty());
    let pause = source(&app, canvas, "input-trace-pause");
    finish_field(
        &mut app,
        canvas,
        pause,
        UiEventId::Command.at(UiEventPhase::End),
    );
    assert!(thread.handle().read().snapshot.play_input_trace_paused);
    let resume = source(&app, canvas, "input-trace-pause");
    finish_field(
        &mut app,
        canvas,
        resume,
        UiEventId::Command.at(UiEventPhase::End),
    );
    assert!(!thread.handle().read().snapshot.play_input_trace_paused);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
