//! An editor for this crate's tests: a linked session of the declarations the
//! tests make, on a project folder of its own, over a host that answers the
//! routes a test hands it and plays back the actions a test makes.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

use acacia_editor_rs::native::{HostRequest, PresentationOperation};
use acacia_editor_rs::ui::{
    UiActionBatch, UiActionCursor, UiActionEvent, UiActionModifiers, UiActionPayload, UiActionPayloadData, UiElementId,
    UiEventKey, UiMessageRootKind, UiMessageWriter, UiOptionActionReadError, UiPointerButton, UiPointerButtons,
    UiPointerFacts, UiPointerId, UiPointerType, UiUnitScalar,
};
use acacia_editor_rs::{LinkedEditorSession, LinkedEditors, Value, json};
use acacia_script_rs::editor::menu_item;

/// The plugin the declarations of this crate's tests belong to.
const PLUGIN: &str = env!("CARGO_CRATE_NAME");
const RUN: &str = "menu:Tests/Audio Session Editor/Run";

type Task = Box<dyn FnOnce()>;

thread_local! {
    static TASK: RefCell<Option<Task>> = const { RefCell::new(None) };
}

#[menu_item("Tests/Audio Session Editor/Run")]
fn run_task() {
    let task = TASK.take().expect("a task handed over by Editor::inside");
    task();
}

/// One action on an element of a window's document.
type Action = (UiEventKey, &'static str);

pub(crate) struct Editor {
    linked: LinkedEditorSession,
    project: tempfile::TempDir,
    routes: Rc<RefCell<Vec<String>>>,
    actions: Rc<RefCell<Vec<Action>>>,
}

impl Editor {
    /// An editor whose host answers each route with `answer`.
    pub(crate) fn new(answer: impl Fn(&str, &Value) -> Result<Value, String> + 'static) -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        let routes = Rc::new(RefCell::new(Vec::new()));
        let actions = Rc::new(RefCell::new(Vec::new()));
        let asked = Rc::clone(&routes);
        let played = Rc::clone(&actions);
        let tokens = Cell::new(1_u64 << 63);
        let host = Box::new(move |request| match request {
            HostRequest::Editor { api, arguments } => {
                let answered = answer(&api, &arguments);
                asked.borrow_mut().push(api);
                answered
            }
            HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
            HostRequest::Presentation {
                operation: PresentationOperation::ReadActions { cursor },
                ..
            } => Ok(json!(read_actions(&played.borrow(), cursor))),
            HostRequest::Presentation { .. } => Err("This editor has no UI to present on".into()),
            HostRequest::PluginFunction { .. } => Err("This editor links no other plugin".into()),
        });
        let linked = LinkedEditorSession::default();
        let failures = linked
            .initialize(
                &BTreeSet::from([PLUGIN.to_owned()]),
                Some(project.path()),
                &Value::Null,
                host,
            )
            .unwrap();
        assert_eq!(failures, json!([]));
        Self {
            linked,
            project,
            routes,
            actions,
        }
    }

    pub(crate) fn project(&self) -> &Path {
        self.project.path()
    }

    /// The routes asked since the last call, oldest first.
    pub(crate) fn routes(&self) -> Vec<String> {
        self.routes.take()
    }

    /// Run `task` inside an editor callback, where the editor context is.
    pub(crate) fn inside<R: 'static>(&self, task: impl FnOnce() -> R + 'static) -> R {
        let result = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&result);
        TASK.set(Some(Box::new(move || *slot.borrow_mut() = Some(task()))));
        if let Err(failure) = self.linked.call("command", &json!(RUN)) {
            panic!("{failure}");
        }
        result.take().expect("the task ran")
    }

    pub(crate) fn call(&self, operation: &str, arguments: Value) -> Value {
        self.linked
            .call(operation, &arguments)
            .unwrap_or_else(|failure| panic!("{operation}: {failure}"))
    }

    /// Make `actions` on the window `id` and present it, which hands them to
    /// its handlers in order.
    pub(crate) fn act(&self, id: &str, actions: &[Action]) {
        self.actions.borrow_mut().extend_from_slice(actions);
        self.call("windowPresent", json!({ id: 1 }));
    }
}

/// The actions from `cursor` on, as the editor's action stream answers a read.
fn read_actions(actions: &[Action], cursor: u64) -> Vec<u8> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::ActionBatch);
    let events: Vec<_> = (cursor..)
        .zip(actions.iter().skip(usize::try_from(cursor).unwrap()))
        .map(|(sequence, (event, id))| pointer(&mut writer, sequence, *event, id))
        .collect();
    let events = writer.push_list(&events).unwrap();
    writer
        .finish(&UiActionBatch {
            first_cursor: UiActionCursor::new(cursor),
            next_cursor: UiActionCursor::new(actions.len() as u64),
            error: UiOptionActionReadError::none(),
            events,
        })
        .unwrap()
}

fn pointer(writer: &mut UiMessageWriter, sequence: u64, event: UiEventKey, id: &str) -> UiActionEvent {
    let facts = UiPointerFacts {
        pointer: UiPointerId::new(1),
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::Primary,
        buttons: UiPointerButtons::PRIMARY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UiUnitScalar::ONE,
        click_count: 1,
    };
    let mut action = UiActionEvent::new(
        1,
        sequence,
        1,
        UiElementId::new(1, 1),
        event,
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts)),
    )
    .unwrap();
    action.authored_id = writer.push_str(id).unwrap();
    action
}
