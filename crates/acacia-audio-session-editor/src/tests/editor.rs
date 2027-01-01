//! An editor for the audio editor crates' tests: a linked session of the
//! declarations the tests make, on a project folder of its own, over a host
//! that answers the routes a test hands it and plays back the actions a test
//! makes. With its panel window open, the presentation finds every element,
//! keeps the text last set on each, and lends a [`PanelHost`] to a panel.
//! The authoring, mixer and media editor crates include this file as it is.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

use acacia_audio_session_editor::document::{AudioPanel, DocumentSession, PanelHost, panels_for};
use acacia_editor_rs::native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent};
use acacia_editor_rs::{
    CodeLoadReason, EditorGui, EditorWindow, LinkedEditorSession, LinkedEditors, Value, editor_window, json, menu_item,
};
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIBindingId, UICommandError, UIDispatchPhase, UIEvent, UIEventId,
    UIEventKey, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType,
    UIPropertyId, UIValue,
};

/// The plugin the declarations of the including crate's tests belong to.
const PLUGIN: &str = env!("CARGO_CRATE_NAME");
const RUN: &str = "menu:Tests/Audio Editor/Run";
const PANEL_WINDOW: &str = "tests.audio-editor.panel";

type Task = Box<dyn FnOnce()>;

thread_local! {
    static TASK: RefCell<Option<Task>> = const { RefCell::new(None) };
    static GUI: RefCell<Option<EditorGui<PanelWindow>>> = const { RefCell::new(None) };
}

#[menu_item("Tests/Audio Editor/Run")]
fn run_task() {
    let task = TASK.take().expect("a task handed over by Editor::inside");
    task();
}

/// A window with no document of its own, whose presentation panels borrow.
#[derive(Default)]
pub(crate) struct PanelWindow;

#[editor_window(id = "tests.audio-editor.panel")]
impl EditorWindow for PanelWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        GUI.set(Some(gui.clone()));
        Ok(())
    }
}

/// One action on an element of a window's document.
type Played = (UIEventKey, &'static str);

#[derive(Clone)]
enum QueuedAction {
    Pointer(UIEventKey, &'static str),
    Text(&'static str, String),
}

/// The documents of the open windows as the presentation knows them: the
/// authored id of each element found, in the order found, the text last set
/// on each, each text written to a binding, and the element or binding it
/// refuses to write. Until presenting is enabled (e.g. via [`Editor::with_panel_window`]
/// or [`Editor::with_presenting`]), the editor has no UI to present on.
struct Shown {
    presenting: bool,
    ready: bool,
    instance: u64,
    elements: Vec<String>,
    texts: BTreeMap<String, String>,
    bindings: Vec<(UIBindingId, String)>,
    refused: Option<String>,
    refused_binding: Option<UIBindingId>,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            presenting: false,
            ready: true,
            instance: 1,
            elements: Vec::new(),
            texts: BTreeMap::new(),
            bindings: Vec::new(),
            refused: None,
            refused_binding: None,
        }
    }
}

impl Shown {
    fn answer(&mut self, operation: PresentationOperation) -> Result<Value, String> {
        if !self.presenting {
            return Err("This editor has no UI to present on".into());
        }
        match operation {
            PresentationOperation::DocumentInstance => Ok(json!(self.instance)),
            PresentationOperation::Root => Ok(if self.ready {
                json!((1_u64 << 32) | 1)
            } else {
                Value::Null
            }),
            PresentationOperation::GetElement { element } => {
                let valid = self.ready
                    && usize::try_from(element as u32)
                        .ok()
                        .and_then(|slot| slot.checked_sub(1))
                        .is_some_and(|index| index < self.elements.len());
                Ok(json!(valid))
            }
            PresentationOperation::GetElementById { id } => {
                if !self.ready {
                    Ok(Value::Null)
                } else {
                    let index = match self.elements.iter().position(|known| *known == id) {
                        Some(index) => index,
                        None => {
                            self.elements.push(id);
                            self.elements.len() - 1
                        }
                    };
                    let slot = u64::try_from(index).unwrap() + 1;
                    Ok(json!((1_u64 << 32) | slot))
                }
            }
            PresentationOperation::ResolveState { .. } => Ok(json!(1_u32)),
            PresentationOperation::Apply { op } => {
                match op {
                    EditorDomOp::SetTextContent { element, text, .. } => {
                        let index = usize::try_from(element as u32).unwrap() - 1;
                        if self.refused.as_ref() == Some(&self.elements[index]) {
                            return Err(format!("The presentation cannot show '{}'", self.elements[index]));
                        }
                        self.texts.insert(self.elements[index].clone(), text);
                    }
                    EditorDomOp::SetBinding { binding, value, .. } => {
                        if self.refused_binding == Some(binding) {
                            return Err("The presentation cannot write binding".into());
                        }
                        if let UIValue::Text(text) = value {
                            self.bindings.push((binding, text));
                        }
                    }
                    _ => {}
                }
                Ok(json!(Ok::<(), UICommandError>(())))
            }
            PresentationOperation::TakeEvents => Ok(json!([])),
        }
    }
}

pub(crate) struct Editor {
    linked: LinkedEditorSession,
    project: tempfile::TempDir,
    routes: Rc<RefCell<Vec<(String, Value)>>>,
    actions: Rc<RefCell<Vec<QueuedAction>>>,
    shown: Rc<RefCell<Shown>>,
}

impl Editor {
    /// An editor whose host answers each route with `answer`.
    pub(crate) fn new(answer: impl Fn(&str, &Value) -> Result<Value, String> + 'static) -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        let routes = Rc::new(RefCell::new(Vec::new()));
        let actions = Rc::new(RefCell::new(Vec::new()));
        let shown = Rc::new(RefCell::new(Shown::default()));
        let asked = Rc::clone(&routes);
        let played = Rc::clone(&actions);
        let presented = Rc::clone(&shown);
        let tokens = Cell::new(1_u64 << 63);
        let host = Box::new(move |request| match request {
            HostRequest::Editor { api, arguments } => {
                let answered = answer(&api, &arguments).map_err(|message| acacia_editor_protocol::EditorHostError {
                    kind: acacia_editor_protocol::EditorHostErrorKind::HostFailure,
                    message,
                });
                asked.borrow_mut().push((api, arguments));
                answered
            }
            HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
            HostRequest::Presentation {
                operation: PresentationOperation::TakeEvents,
                ..
            } => {
                let drained = std::mem::take(&mut *played.borrow_mut());
                Ok(json!(drain_events(&drained)))
            }
            HostRequest::Presentation { operation, .. } => {
                presented
                    .borrow_mut()
                    .answer(operation)
                    .map_err(|message| acacia_editor_protocol::EditorHostError {
                        kind: acacia_editor_protocol::EditorHostErrorKind::State,
                        message,
                    })
            }
        });
        let linked = LinkedEditorSession::default();
        let failures = linked
            .initialize(
                &BTreeSet::from([PLUGIN.to_owned()]),
                Some(project.path()),
                &Value::Null,
                CodeLoadReason::Initial,
                host,
            )
            .unwrap();
        assert_eq!(failures, json!([]));
        Self {
            linked,
            project,
            routes,
            actions,
            shown,
        }
    }

    /// An editor whose host answers the asset routes from `assets` and the
    /// revision of a settings page, and no other route.
    pub(crate) fn over(assets: &Assets) -> Self {
        let assets = assets.clone();
        Self::new(move |route, arguments| {
            assets
                .answer(route, arguments)
                .unwrap_or_else(|| Err(format!("No route '{route}' in this editor")))
        })
    }

    /// Enable the UI presentation without opening the panel window.
    pub(crate) fn with_presenting(self) -> Self {
        self.shown.borrow_mut().presenting = true;
        self
    }

    /// Open the panel window on a canvas, which [`with_host`] presents on.
    pub(crate) fn with_panel_window(self) -> Self {
        self.shown.borrow_mut().presenting = true;
        self.call("windowOpen", json!(PANEL_WINDOW));
        self.call("windowPresent", json!({ PANEL_WINDOW: 1 }));
        self
    }

    pub(crate) fn project(&self) -> &Path {
        self.project.path()
    }

    /// Write `text` to the project file at the project-relative `path`.
    pub(crate) fn with_file(self, path: &str, text: &str) -> Self {
        let file = self.project.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
        self
    }

    /// The routes asked since the last call, oldest first.
    pub(crate) fn routes(&self) -> Vec<String> {
        self.routes.take().into_iter().map(|(route, _)| route).collect()
    }

    /// The arguments of each time `route` was asked since the last call to
    /// [`Self::routes`], oldest first.
    pub(crate) fn asked(&self, route: &str) -> Vec<Value> {
        self.routes
            .borrow()
            .iter()
            .filter(|(asked, _)| asked == route)
            .map(|(_, arguments)| arguments.clone())
            .collect()
    }

    /// The text the panel window's presentation last set on the element `id`.
    pub(crate) fn shown(&self, id: &str) -> Option<String> {
        self.shown.borrow().texts.get(id).cloned()
    }

    /// Refuse to set text on the element `id` from now on, as a presentation
    /// that cannot show it does, or with `None`, refuse nothing again.
    pub(crate) fn refuse_text(&self, id: Option<&str>) {
        self.shown.borrow_mut().refused = id.map(str::to_owned);
    }

    /// Refuse to write binding `name` from now on, or with `None`, refuse none.
    pub(crate) fn refuse_binding(&self, name: Option<&str>) {
        self.shown.borrow_mut().refused_binding = name.map(UIBindingId::from_name);
    }

    /// Control whether `GetElementById` finds elements or reports not mounted yet.
    pub(crate) fn set_ready(&self, ready: bool) {
        self.shown.borrow_mut().ready = ready;
    }

    /// Advance the document instance returned by `DocumentInstance`.
    pub(crate) fn next_document_instance(&self) {
        self.shown.borrow_mut().instance += 1;
    }

    /// The text the presentation last wrote to the binding `name`.
    pub(crate) fn bound(&self, name: &str) -> Option<String> {
        let binding = UIBindingId::from_name(name);
        self.shown
            .borrow()
            .bindings
            .iter()
            .rev()
            .find(|(written, _)| *written == binding)
            .map(|(_, text)| text.clone())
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
    pub(crate) fn act(&self, id: &str, actions: &[Played]) {
        self.actions.borrow_mut().extend(
            actions
                .iter()
                .map(|(event, target)| QueuedAction::Pointer(*event, target)),
        );
        self.call("windowPresent", json!({ id: 1 }));
    }

    /// Click `target` on `window` and present it.
    pub(crate) fn click(&self, window: &str, target: &'static str) {
        self.actions
            .borrow_mut()
            .push(QueuedAction::Pointer(UIEventId::Click.at(UIEventPhase::End), target));
        self.call("windowPresent", json!({ window: 1 }));
    }

    /// Type `text` into `target` on `window` and present it.
    pub(crate) fn type_text(&self, window: &str, target: &'static str, text: &str) {
        self.actions
            .borrow_mut()
            .push(QueuedAction::Text(target, text.to_owned()));
        self.call("windowPresent", json!({ window: 1 }));
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        GUI.take();
    }
}

/// A new panel as the registration `id` for `data_type` documents makes it.
/// Call it once an [`Editor`] has filled the registry.
pub(crate) fn panel(data_type: &str, id: &str) -> Box<dyn AudioPanel> {
    let registration = panels_for(data_type)
        .into_iter()
        .find(|registration| registration.id == id)
        .unwrap_or_else(|| panic!("no panel '{id}' for {data_type}"));
    (registration.make)()
}

/// Run `task` on the panel window's GUI, as a window's update would. Call it
/// inside [`Editor::inside`], with the panel window open.
pub(crate) fn with_panel_gui<R>(task: impl FnOnce(&EditorGui<PanelWindow>) -> R) -> R {
    GUI.with_borrow(|gui| task(gui.as_ref().expect("the panel window is open")))
}

/// Run `task` on a panel host over `document`, presenting on the panel
/// window. Call it inside [`Editor::inside`], with the panel window open.
pub(crate) fn with_host<R>(document: &mut DocumentSession, task: impl FnOnce(&mut PanelHost<'_>) -> R) -> R {
    let doc = with_panel_gui(EditorGui::document)
        .unwrap()
        .expect("the panel window has mounted its canvas");
    task(&mut PanelHost {
        document,
        presentation: &doc,
    })
}

/// Hand `actions` in turn to `panel` over `document`, as a deck does, and stop
/// at the first the panel refuses.
pub(crate) fn act_on(
    panel: &mut dyn AudioPanel,
    document: &mut DocumentSession,
    actions: &[Action],
) -> Result<(), acacia_audio_session_editor::document::PanelError> {
    with_host(document, |host| {
        actions.iter().try_for_each(|action| panel.action(host, action.event()))
    })
}

/// An owned UI event for audio panel tests.
pub(crate) struct Action(UIEvent);

impl Action {
    /// The text of the element `id` changed to `text`.
    pub(crate) fn typed(id: &str, text: &str) -> Self {
        let item = text_wire(0, id, text);
        Self(item.decode(1).unwrap())
    }

    /// The element `id` was clicked.
    pub(crate) fn clicked(id: &str) -> Self {
        let item = pointer_wire(0, UIEventId::Click.at(UIEventPhase::End), id);
        Self(item.decode(1).unwrap())
    }

    /// The event as a panel receives it.
    pub(crate) fn event(&self) -> &UIEvent {
        &self.0
    }
}

fn drain_events(actions: &[QueuedAction]) -> Vec<PresentationUIEvent> {
    actions
        .iter()
        .enumerate()
        .map(|(sequence, entry)| match entry {
            QueuedAction::Pointer(event, id) => pointer_wire(sequence as u64, *event, id),
            QueuedAction::Text(id, text) => text_wire(sequence as u64, id, text),
        })
        .collect()
}

fn wire_event(sequence: u64, key: UIEventKey, id: &str, payload: &UIActionPayloadData) -> PresentationUIEvent {
    let entity = UIEvent::new("", false, false).target();
    let event = acacia_ui_api::engine::event_from_action(acacia_ui_api::engine::UIActionEventInit {
        canvas: entity,
        frame: 1,
        sequence,
        window: Default::default(),
        target: entity,
        current_target: entity,
        dispatch_phase: UIDispatchPhase::Target,
        key,
        modifiers: UIActionModifiers::NONE,
        authored_id: id.to_owned(),
        collection_view: None,
        collection_key: None,
        payload,
    })
    .unwrap();
    let wire = acacia_ui_api::event_codec::encode_ui_event(&event).unwrap();
    PresentationUIEvent {
        frame: 1,
        sequence,
        wire,
    }
}

fn pointer_wire(sequence: u64, event: UIEventKey, id: &str) -> PresentationUIEvent {
    let facts = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: 1.0,
        click_count: 1,
    };
    wire_event(sequence, event, id, &UIActionPayloadData::Pointer(facts))
}

fn text_wire(sequence: u64, id: &str, text: &str) -> PresentationUIEvent {
    wire_event(
        sequence,
        UIEventKey::input(UIPropertyId::TEXT),
        id,
        &UIActionPayloadData::Value(UIValue::Text(text.to_owned())),
    )
}

/// An asset as the host's asset routes serve it.
struct Asset {
    id: String,
    path: String,
    text: String,
    revision: u32,
}

impl Asset {
    fn info(&self) -> Value {
        json!({ "id": self.id, "name": self.id, "path": self.path })
    }
}

/// The project's assets as the host's asset routes serve them. Settings pages
/// read from the project's files, all at one revision.
#[derive(Clone, Default)]
pub(crate) struct Assets(Rc<RefCell<Vec<Asset>>>);

impl Assets {
    pub(crate) fn with(self, id: &str, path: &str, text: &str) -> Self {
        self.0.borrow_mut().push(Asset {
            id: id.to_owned(),
            path: path.to_owned(),
            text: text.to_owned(),
            revision: 1,
        });
        self
    }

    /// The text the asset `id` holds now.
    pub(crate) fn text(&self, id: &str) -> String {
        self.0
            .borrow()
            .iter()
            .find(|asset| asset.id == id)
            .map(|asset| asset.text.clone())
            .expect("a known asset")
    }

    /// The answer to an asset route or a settings page's revision, or `None`
    /// for any other route.
    pub(crate) fn answer(&self, route: &str, arguments: &Value) -> Option<Result<Value, String>> {
        use acacia_editor_protocol::routes::api;
        let mut assets = self.0.borrow_mut();
        let id = arguments["id"].as_str().unwrap_or_default();
        let path = arguments["path"].as_str().unwrap_or_default();
        let by_id = assets.iter().position(|asset| asset.id == id);
        let by_path = assets.iter().position(|asset| asset.path == path);
        let missing = || format!("No asset '{id}{path}'");
        Some(match route {
            api::EDITOR_SESSION_ASSETS_READ_BYTES => by_id
                .map(|at| json!(encode(assets[at].text.as_bytes())))
                .ok_or_else(missing),
            api::EDITOR_SESSION_ASSETS_GET_SOURCE_REVISION => by_id
                .map(|at| json!(format!("r{}", assets[at].revision)))
                .ok_or_else(missing),
            api::EDITOR_SESSION_ASSETS_WRITE_BYTES => by_path
                .map(|at| {
                    let asset = &mut assets[at];
                    asset.text = String::from_utf8(decode(arguments["bytes"].as_str().unwrap_or_default())).unwrap();
                    asset.revision += 1;
                    json!(asset.id)
                })
                .ok_or_else(missing),
            api::EDITOR_SESSION_ASSETS_GET_ASSET => Ok(by_id.map_or(Value::Null, |at| assets[at].info())),
            api::EDITOR_SESSION_ASSETS_GET_ASSET_AT_PATH => Ok(by_path.map_or(Value::Null, |at| assets[at].info())),
            api::EDITOR_SESSION_ASSETS_SEARCH => {
                Ok(json!({ "assets": assets.iter().map(Asset::info).collect::<Vec<_>>() }))
            }
            api::EDITOR_SESSION_SETTINGS_PAGE_GET_REVISION => Ok(json!("r1")),
            _ => return None,
        })
    }
}

/// Standard base64, which the asset byte routes carry. Not every crate that
/// includes this file depends on a base64 crate.
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |word, (at, byte)| word | u32::from(*byte) << (16 - 8 * at));
        for at in 0..4 {
            text.push(if at <= chunk.len() {
                char::from(BASE64[(word >> (18 - 6 * at)) as usize & 63])
            } else {
                '='
            });
        }
    }
    text
}

fn decode(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for chunk in text.as_bytes().chunks(4) {
        let digits: Vec<u32> = chunk
            .iter()
            .take_while(|digit| **digit != b'=')
            .map(|digit| BASE64.iter().position(|known| known == digit).unwrap() as u32)
            .collect();
        let word = digits
            .iter()
            .enumerate()
            .fold(0_u32, |word, (at, digit)| word | digit << (18 - 6 * at));
        bytes.extend((0..digits.len().saturating_sub(1)).map(|at| (word >> (16 - 8 * at)) as u8));
    }
    bytes
}
