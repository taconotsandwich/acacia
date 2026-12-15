use super::*;

const WINDOW: WindowId = WindowId(2);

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
    let other = dialogs.open(WindowId(3), false, Vec::new()).unwrap();
    assert_ne!(first, other, "ids are unique across windows");

    let mut requests = dialogs.take_requests();
    requests.sort_by_key(|request| request.window);
    assert_eq!(
        requests[0],
        WindowFileDialogRequest {
            id: first,
            window: WINDOW,
            multiple: true,
            extensions: vec!["png".to_owned()],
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
    assert!(!dialogs.finish(WindowId(3), id, chosen.clone()), "another window's");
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
