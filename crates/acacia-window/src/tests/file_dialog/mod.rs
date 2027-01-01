use acacia_core::engine::window_id_from_raw;
use acacia_ecs::World;

use super::*;
use crate::{PRIMARY_WINDOW_ID, WindowDescriptor, WindowState};

const WINDOW: WindowId = window_id_from_raw(2);

fn world_with_native_dialogs(native: bool) -> World {
    let mut world = World::new();
    let state = WindowState::default();
    let mut windows = Windows::from_primary(state.clone());
    let _ = windows.create(&WindowDescriptor::default());
    world.insert_resource(windows);
    world.insert_resource(state);
    let mut dialogs = WindowFileDialogs::default();
    dialogs.set_native(native);
    world.insert_resource(dialogs);
    world
}

#[test]
fn a_dialog_is_asked_only_of_a_host_that_shows_one_and_one_at_a_time() {
    let mut dialogs = WindowFileDialogs::default();
    assert!(!dialogs.native());
    assert_eq!(dialogs.open(WINDOW, false, Vec::new()), None, "no host shows it");
    dialogs.set_native(true);
    assert!(dialogs.native());
    let first = dialogs.open(WINDOW, true, vec!["png".to_owned()]).unwrap();
    assert_eq!(
        dialogs.open(WINDOW, false, Vec::new()),
        None,
        "the window shows one dialog at a time"
    );
    let other = dialogs.open(window_id_from_raw(3), false, Vec::new()).unwrap();
    assert_ne!(first, other, "ids are unique across windows");

    let mut requests = dialogs.take_requests();
    requests.sort_by_key(|request| request.window);
    assert_eq!(
        requests[0],
        WindowFileDialogRequest {
            id: first,
            window: WINDOW,
            mode: WindowFileDialogMode::Open,
            title: None,
            directory: None,
            default_name: None,
            multiple: true,
            filters: vec![FileDialogFilter {
                name: "Accepted files".to_owned(),
                extensions: vec!["png".to_owned()],
            }],
        }
    );
    assert_eq!(requests.len(), 2);
    assert!(dialogs.take_requests().is_empty(), "a request is taken once");
    assert!(dialogs.is_open(WINDOW, first), "and stays open until it is answered");
}

#[test]
fn an_answer_belongs_to_the_request_it_names() {
    let mut dialogs = WindowFileDialogs::default();
    dialogs.set_native(true);
    let id = dialogs.open(WINDOW, false, Vec::new()).unwrap();
    let chosen = Ok(Some(vec![PathBuf::from("/tmp/a.txt")]));
    assert!(
        !dialogs.finish(window_id_from_raw(3), id, chosen.clone()),
        "another window's"
    );
    assert!(
        !dialogs.finish(WINDOW, WindowFileDialogId(id.0 + 1), Ok(None)),
        "another request's"
    );
    assert_eq!(dialogs.take_result(WINDOW, id), None, "nothing is answered yet");
    assert!(dialogs.finish(WINDOW, id, chosen.clone()));
    assert!(!dialogs.is_open(WINDOW, id));
    assert!(!dialogs.finish(WINDOW, id, Ok(None)), "a request is answered once");

    let next = dialogs.open(WINDOW, false, Vec::new()).unwrap();
    let error = WindowFileDialogError::Unavailable("no portal".to_owned());
    assert!(dialogs.finish(WINDOW, next, Err(error.clone())));
    assert_eq!(
        dialogs.take_result(WINDOW, next),
        Some(WindowFileDialogResult {
            id: next,
            result: Err(error),
        }),
        "one answer is taken by its id"
    );
    assert_eq!(
        dialogs.take_result(WINDOW, id),
        Some(WindowFileDialogResult { id, result: chosen }),
        "and leaves the others"
    );
    assert_eq!(dialogs.take_result(WINDOW, id), None);
}

#[test]
fn filter_validation_rejects_dots_empty_and_partial_wildcards_and_accepts_star() {
    let valid = FileDialogOptions {
        filters: vec![
            FileDialogFilter {
                name: "Images".to_owned(),
                extensions: vec!["png".to_owned(), "jpg".to_owned()],
            },
            FileDialogFilter {
                name: "All files".to_owned(),
                extensions: vec!["*".to_owned()],
            },
        ],
        ..FileDialogOptions::default()
    };
    assert_eq!(check_file_dialog_options(&valid), Ok(()));

    let bad_cases: &[(&str, Vec<&str>)] = &[
        ("", vec!["png"]),
        ("   ", vec!["png"]),
        ("Empty exts", vec![]),
        ("Empty ext", vec![""]),
        ("Leading dot", vec![".png"]),
        ("Compound dot", vec!["tar.gz"]),
        ("Star dot", vec!["*.png"]),
        ("Partial star", vec!["pn*"]),
        ("Slash", vec!["a/b"]),
        ("Backslash", vec!["a\\b"]),
        ("Whitespace", vec!["png "]),
        ("Nul", vec!["png\0"]),
        ("Name\0Nul", vec!["png"]),
    ];
    for (name, exts) in bad_cases {
        let options = FileDialogOptions {
            filters: vec![FileDialogFilter {
                name: (*name).to_owned(),
                extensions: exts.iter().map(|s| (*s).to_owned()).collect(),
            }],
            ..FileDialogOptions::default()
        };
        assert!(
            matches!(
                check_file_dialog_options(&options),
                Err(WindowError::InvalidFileDialogFilter(_))
            ),
            "expected filter ({name:?}, {exts:?}) to be refused"
        );
    }
}

#[test]
fn open_and_save_tasks_share_busy_rule_with_each_other_and_ui_inputs() {
    let mut world = world_with_native_dialogs(true);

    let options = FileDialogOptions {
        title: Some("Pick sprites".to_owned()),
        directory: Some("/assets".to_owned()),
        default_name: Some("hero.png".to_owned()),
        filters: vec![FileDialogFilter {
            name: "PNG".to_owned(),
            extensions: vec!["png".to_owned()],
        }],
        allow_multiple: true,
    };
    let open_task = open_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, options.clone()).expect("open dialog");
    assert!(!open_task.is_done());

    // Busy across open, save, and UI file input on the same window.
    assert_eq!(
        open_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, FileDialogOptions::default()).err(),
        Some(WindowError::FileDialogBusy)
    );
    assert_eq!(
        save_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, FileDialogOptions::default()).err(),
        Some(WindowError::FileDialogBusy)
    );
    assert_eq!(
        world
            .resource_mut::<WindowFileDialogs>()
            .open(PRIMARY_WINDOW_ID, false, Vec::new()),
        None
    );

    let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].mode, WindowFileDialogMode::Open);
    assert_eq!(asked[0].title.as_deref(), Some("Pick sprites"));
    assert_eq!(asked[0].directory.as_deref(), Some("/assets"));
    assert_eq!(asked[0].default_name.as_deref(), Some("hero.png"));
    assert!(asked[0].multiple);
    assert_eq!(asked[0].filters, options.filters);

    assert!(world.resource_mut::<WindowFileDialogs>().finish(
        PRIMARY_WINDOW_ID,
        asked[0].id,
        Ok(Some(vec![
            PathBuf::from("/assets/a.png"),
            PathBuf::from("/assets/b.png")
        ])),
    ));
    assert_eq!(
        open_task.try_take().ok(),
        Some(Ok(Some(vec!["/assets/a.png".to_owned(), "/assets/b.png".to_owned()])))
    );

    // UI file input open blocks script save dialog with FileDialogBusy.
    let ui_id = world
        .resource_mut::<WindowFileDialogs>()
        .open(PRIMARY_WINDOW_ID, false, vec!["txt".to_owned()])
        .unwrap();
    assert_eq!(
        save_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, FileDialogOptions::default()).err(),
        Some(WindowError::FileDialogBusy)
    );
    assert!(
        world
            .resource_mut::<WindowFileDialogs>()
            .finish(PRIMARY_WINDOW_ID, ui_id, Ok(None),)
    );

    // Save dialog returns single Option<String> and None when dismissed.
    let save_task = save_window_file_dialog(
        &mut world,
        PRIMARY_WINDOW_ID,
        FileDialogOptions {
            default_name: Some("save.dat".to_owned()),
            allow_multiple: true,
            ..FileDialogOptions::default()
        },
    )
    .expect("save dialog");
    let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].mode, WindowFileDialogMode::Save);
    assert!(!asked[0].multiple, "save dialogs never allow multiple");
    assert!(world.resource_mut::<WindowFileDialogs>().finish(
        PRIMARY_WINDOW_ID,
        asked[0].id,
        Ok(Some(vec![PathBuf::from("/saves/slot1.dat")])),
    ));
    assert_eq!(save_task.try_take().ok(), Some(Ok(Some("/saves/slot1.dat".to_owned()))));

    let dismissed =
        save_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, FileDialogOptions::default()).expect("dismissed save");
    let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
    assert!(
        world
            .resource_mut::<WindowFileDialogs>()
            .finish(PRIMARY_WINDOW_ID, asked[0].id, Ok(None),)
    );
    assert_eq!(dismissed.try_take().ok(), Some(Ok(None)));
}

#[test]
fn dialog_task_ends_in_error_when_window_closes_or_world_drops() {
    let mut world = world_with_native_dialogs(true);
    let secondary = window_id_from_raw(1);
    let task = open_window_file_dialog(&mut world, secondary, FileDialogOptions::default()).expect("secondary dialog");
    assert!(!task.is_done());

    world.resource_mut::<WindowFileDialogs>().remove_window(secondary);
    assert!(task.is_done());
    assert_eq!(task.try_take().ok(), Some(Err(WindowError::UnknownWindow(secondary))));

    let on_drop =
        open_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, FileDialogOptions::default()).expect("drop dialog");
    assert!(!on_drop.is_done());
    drop(world);
    assert!(on_drop.is_done());
    assert_eq!(
        on_drop.try_take().ok(),
        Some(Err(WindowError::UnknownWindow(PRIMARY_WINDOW_ID)))
    );
}

#[test]
fn unavailable_host_or_unknown_window_refuses_dialog() {
    let mut world = world_with_native_dialogs(false);
    assert_eq!(
        open_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, FileDialogOptions::default()).err(),
        Some(WindowError::FileDialogUnavailable)
    );
    world.resource_mut::<WindowFileDialogs>().set_native(true);
    assert_eq!(
        open_window_file_dialog(&mut world, window_id_from_raw(99), FileDialogOptions::default()).err(),
        Some(WindowError::UnknownWindow(window_id_from_raw(99)))
    );
}

#[cfg(unix)]
#[test]
fn non_utf8_path_is_reported_as_dialog_error_not_dropped() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let mut world = world_with_native_dialogs(true);
    let task = open_window_file_dialog(
        &mut world,
        PRIMARY_WINDOW_ID,
        FileDialogOptions {
            allow_multiple: true,
            ..FileDialogOptions::default()
        },
    )
    .expect("utf8 error dialog");
    let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
    let bad = PathBuf::from(OsString::from_vec(vec![b'/', b't', b'm', b'p', b'/', 0xff, 0xfe]));
    assert!(world.resource_mut::<WindowFileDialogs>().finish(
        PRIMARY_WINDOW_ID,
        asked[0].id,
        Ok(Some(vec![PathBuf::from("/tmp/good.txt"), bad])),
    ));
    assert_eq!(task.try_take().ok(), Some(Err(WindowError::InvalidFileDialogPath)));
}

#[test]
fn unavailable_dialog_logs_reason_when_mapping_to_window_error() {
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct WarnCollector(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for WarnCollector {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() == tracing::Level::WARN
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            if *event.metadata().level() != tracing::Level::WARN {
                return;
            }
            struct Visitor(String);
            impl tracing::field::Visit for Visitor {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if !self.0.is_empty() {
                        self.0.push(' ');
                    }
                    self.0.push_str(&format!("{}={value:?}", field.name()));
                }
            }
            let mut visitor = Visitor(String::new());
            event.record(&mut visitor);
            self.0.lock().unwrap().push(visitor.0);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    let mut world = world_with_native_dialogs(true);
    let task = open_window_file_dialog(&mut world, PRIMARY_WINDOW_ID, FileDialogOptions::default()).expect("open");
    let asked = world.resource_mut::<WindowFileDialogs>().take_requests();

    let collector = WarnCollector::default();
    let settled = acacia_tracing_test_support::with_subscriber(collector.clone(), || {
        world.resource_mut::<WindowFileDialogs>().finish(
            PRIMARY_WINDOW_ID,
            asked[0].id,
            Err(WindowFileDialogError::Unavailable(
                "xdg-desktop-portal unreachable".to_owned(),
            )),
        )
    });
    assert!(settled);
    assert_eq!(task.try_take().ok(), Some(Err(WindowError::FileDialogUnavailable)));

    let warnings = collector.0.lock().unwrap().clone();
    assert!(
        warnings
            .iter()
            .any(|line| line.contains("xdg-desktop-portal unreachable")),
        "expected unavailable reason in WARN logs, got: {warnings:?}"
    );
}
