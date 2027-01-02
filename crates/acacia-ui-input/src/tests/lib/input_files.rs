// Activating a file input asks its window for a file dialog, once at a time,
// with the files the input accepts. The dialog's answer arrives on a later
// frame: files that are not what the input held are `input` then `change`,
// and a dismissed dialog, one that could not be shown or the same files are
// a `cancel` that bubbles (HTML §4.10.5.1.18). Where no host shows file
// dialogs, nothing is asked.

use std::path::PathBuf;

use super::*;
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_mount::systems::controls::file;
use acacia_window::{PRIMARY_WINDOW_ID, WindowFileDialogError, WindowFileDialogRequest, WindowFileDialogs};

const PAGE: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#one { position: absolute; left: 20px; top: 20px; width: 200px; }
#many { position: absolute; left: 20px; top: 100px; width: 200px; }
</style></head><body>
<div id="area">
<input type="file" id="one" accept=".PNG,.jpg">
<input type="file" id="many" multiple>
</div>
</body></html>"##;

const ON_ONE: [f32; 2] = [60.0, 30.0];
const INPUT: (UIEventId, UIEventPhase) = (UIEventId::Input, UIEventPhase::End);
const CHANGE: (UIEventId, UIEventPhase) = (UIEventId::Change, UIEventPhase::End);
const CANCEL: (UIEventId, UIEventPhase) = (UIEventId::Input, UIEventPhase::Cancel);

fn page(native: Option<bool>) -> (World, acacia_core::Entity, Entity, Entity) {
    let (mut world, canvas) = input_canvas(PAGE, 400, 400);
    if let Some(native) = native {
        let mut dialogs = WindowFileDialogs::default();
        dialogs.set_native(native);
        world.insert_resource(dialogs);
    }
    let one = node_index(&world, canvas, "#one");
    let many = node_index(&world, canvas, "#many");
    (world, canvas, one, many)
}

fn requests(world: &mut World) -> Vec<WindowFileDialogRequest> {
    world.resource_mut::<WindowFileDialogs>().take_requests()
}

/// Answer `request` as the host would and route the frame that reads it.
fn answer(
    world: &mut World,
    request: &WindowFileDialogRequest,
    result: Result<Option<Vec<PathBuf>>, WindowFileDialogError>,
) {
    assert!(
        world
            .resource_mut::<WindowFileDialogs>()
            .finish(request.window, request.id, result)
    );
    route_frame(world);
}

fn files(world: &World, canvas: acacia_core::Entity, input: Entity) -> Vec<PathBuf> {
    let store = world.resource::<UIDocumentStore>();
    let views = UIWorldViews::new(world);
    file::files(views.tree(store.get(canvas).unwrap()), input).to_vec()
}

fn chosen(names: &[&str]) -> Option<Vec<PathBuf>> {
    Some(names.iter().map(PathBuf::from).collect())
}

#[test]
fn activating_asks_the_window_for_a_dialog_and_takes_the_files_chosen() {
    let (mut world, canvas, one, _) = page(Some(true));
    click_at(&mut world, ON_ONE);
    let asked = requests(&mut world);
    assert_eq!(asked.len(), 1, "asked in the frame it was activated");
    let request = &asked[0];
    assert_eq!(request.window, PRIMARY_WINDOW_ID);
    assert!(!request.multiple);
    assert_eq!(request.filters.len(), 1);
    assert_eq!(request.filters[0].extensions, ["png", "jpg"]);

    click_at(&mut world, ON_ONE);
    assert!(requests(&mut world).is_empty(), "one dialog at a time");

    answer(&mut world, request, Ok(chosen(&["/a.png", "/b.png"])));
    assert_eq!(files(&world, canvas, one), chosen(&["/a.png"]).unwrap());
    assert_eq!(
        frame_kinds(&world)
            .into_iter()
            .filter(|kind| [INPUT, CHANGE, CANCEL].contains(kind))
            .collect::<Vec<_>>(),
        [INPUT, CHANGE]
    );
    assert_eq!(addressed(&world, CHANGE), [(canvas, one)]);

    click_at(&mut world, ON_ONE);
    let again = requests(&mut world).remove(0);
    answer(&mut world, &again, Ok(chosen(&["/a.png"])));
    assert_eq!(addressed(&world, CANCEL), [(canvas, one)], "the same file is no change");
    assert!(addressed(&world, CHANGE).is_empty());
}

#[test]
fn a_dismissed_dialog_or_one_never_shown_is_a_cancel_that_keeps_the_files() {
    let (mut world, canvas, one, _) = page(Some(true));
    click_at(&mut world, ON_ONE);
    let first = requests(&mut world).remove(0);
    answer(&mut world, &first, Ok(chosen(&["/a.png"])));

    for result in [
        Ok(None),
        Err(WindowFileDialogError::Unavailable("no file dialog here".to_owned())),
    ] {
        click_at(&mut world, ON_ONE);
        let request = requests(&mut world).remove(0);
        answer(&mut world, &request, result);
        let area = node_index(&world, canvas, "#area");
        assert_eq!(
            addressed(&world, CANCEL),
            [(canvas, one)],
            "cancel targets the file input (and bubbles through code listeners)"
        );
        let _ = area;
        assert!(addressed(&world, INPUT).is_empty());
        assert_eq!(files(&world, canvas, one), chosen(&["/a.png"]).unwrap());
    }
}

#[test]
fn the_keys_activate_it_and_multiple_asks_for_more_than_one_file() {
    let (mut world, canvas, one, many) = page(Some(true));
    tab_key(&mut world);
    assert_eq!(focused(&world, canvas), Some(one));
    tap_key(&mut world, &[], "Enter");
    let request = requests(&mut world).remove(0);
    answer(&mut world, &request, Ok(None));

    tab_key(&mut world);
    assert_eq!(focused(&world, canvas), Some(many));
    tap_key(&mut world, &[], "Space");
    let request = requests(&mut world).remove(0);
    assert!(request.multiple);
    assert!(request.filters.is_empty(), "no accept offers every file");
    answer(&mut world, &request, Ok(chosen(&["/x.txt", "/y.txt"])));
    assert_eq!(files(&world, canvas, many), chosen(&["/x.txt", "/y.txt"]).unwrap());
}

#[test]
fn where_no_host_shows_file_dialogs_activating_asks_nothing() {
    for native in [None, Some(false)] {
        let (mut world, canvas, one, _) = page(native);
        click_at(&mut world, ON_ONE);
        let store = world.resource::<UIDocumentStore>();
        assert_eq!(file::dialog(store.get(canvas).unwrap()), None, "{native:?}");
        drop(store);
        assert!(addressed(&world, CANCEL).is_empty());
        if native.is_some() {
            assert!(requests(&mut world).is_empty());
            world.resource_mut::<WindowFileDialogs>().set_native(true);
            click_at(&mut world, ON_ONE);
            assert_eq!(requests(&mut world).len(), 1, "a host showing them later is asked");
        }
        assert!(files(&world, canvas, one).is_empty());
    }
}

#[test]
fn dialog_answers_dispatch_input_change_and_cancel_in_the_receiving_pass() {
    use acacia_ui_api::{UIDispatchOutcome, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerOptions};
    use std::sync::{Arc, Mutex};

    struct Observe(Arc<Mutex<Vec<String>>>);
    impl UIListenerCallback for Observe {
        fn call(&self, _: &mut World, call: UIListenerCall<'_>, _: &mut UIDispatchOutcome) {
            self.0.lock().unwrap().push(call.event.event_type().to_owned());
        }
        fn owner(&self) -> UIListenerHostKind {
            UIListenerHostKind::Engine
        }
    }
    let (mut world, canvas, one, _) = page(Some(true));
    let seen = Arc::new(Mutex::new(Vec::new()));
    with_canvas_mut(&mut world, canvas, |world, state| {
        for event_type in ["input", "change", "cancel"] {
            let options = UIListenerOptions::default()
                .with_capture(false)
                .with_passive(true)
                .with_once(false);
            let observe = Arc::new(Observe(seen.clone()));
            state
                .add_event_listener(world, one, event_type, options, observe)
                .unwrap();
        }
    });

    click_at(&mut world, ON_ONE);
    let request = requests(&mut world).remove(0);
    answer(&mut world, &request, Ok(chosen(&["/a.png"])));
    assert_eq!(*seen.lock().unwrap(), ["input", "change"]);

    click_at(&mut world, ON_ONE);
    let request = requests(&mut world).remove(0);
    answer(&mut world, &request, Ok(None));
    assert_eq!(*seen.lock().unwrap(), ["input", "change", "cancel"]);
}
