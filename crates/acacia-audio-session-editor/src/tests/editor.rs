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
use acacia_editor_rs::native::{HostRequest, PresentationOperation};
use acacia_editor_rs::ui::presentation;
use acacia_editor_rs::ui::{
    UIActionBatch, UIActionCursor, UIActionEvent, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIBindingId,
    UICommandResult, UICommandResultValue, UICommandResultValueData, UIDirectResult, UIDocumentInstanceId, UIElementId,
    UIEventId, UIEventKey, UIEventPhase, UIMessage, UIMessageRootKind, UIMessageWriter, UIOptionActionReadError,
    UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIPresentationCommandData,
    UIPropertyId, UIPropertyValueData, UIUnitScalar, UIValue, UIValueData,
};
use acacia_editor_rs::{EditorGui, EditorWindow, LinkedEditorSession, LinkedEditors, Value, editor_window, json};
use acacia_script_rs::script::editor::menu_item;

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
    fn answer(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        if !self.presenting {
            return Err("This editor has no UI to present on".into());
        }
        let parsed = UIMessage::parse(message).unwrap();
        let commands = parsed.presentation_commands().unwrap();
        let id = commands[0].command().unwrap();
        let value = match commands[0].data().unwrap() {
            UIPresentationCommandData::TryGetDocumentInstance(_) => UICommandResultValue::new(
                UICommandResultValueData::DocumentInstance(UIDocumentInstanceId::new(self.instance)),
            ),
            UIPresentationCommandData::TryFindElement(find) => {
                if !self.ready {
                    UICommandResultValue::none()
                } else {
                    let authored = parsed.string(find.authored_id).unwrap().to_owned();
                    let index = match self.elements.iter().position(|known| *known == authored) {
                        Some(index) => index,
                        None => {
                            self.elements.push(authored);
                            self.elements.len() - 1
                        }
                    };
                    let slot = u64::try_from(index).unwrap() + 1;
                    UICommandResultValue::new(UICommandResultValueData::Element(UIElementId::new(slot, 1)))
                }
            }
            UIPresentationCommandData::WriteControlProperty(set) if set.property == UIPropertyId::TEXT => {
                let UIPropertyValueData::String(text) = set.value.data().unwrap() else {
                    panic!("text set as {:?}", set.value);
                };
                let index = usize::try_from(set.element.slot).unwrap() - 1;
                if self.refused.as_ref() == Some(&self.elements[index]) {
                    return Err(format!("The presentation cannot show '{}'", self.elements[index]));
                }
                let text = parsed.string(text).unwrap().to_owned();
                self.texts.insert(self.elements[index].clone(), text);
                UICommandResultValue::none()
            }
            UIPresentationCommandData::TrySetBinding(set) => {
                if self.refused_binding == Some(set.binding) {
                    return Err("The presentation cannot write binding".into());
                }
                if let Ok(UIValueData::Text(text)) = set.value.data() {
                    let text = parsed.string(text).unwrap().to_owned();
                    self.bindings.push((set.binding, text));
                }
                UICommandResultValue::none()
            }
            _ => UICommandResultValue::none(),
        };
        let mut writer = UIMessageWriter::new(UIMessageRootKind::DirectResult);
        let results = writer.push_list(&[UICommandResult::served(id, value)]).unwrap();
        Ok(writer.finish(&UIDirectResult { results }).unwrap())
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
                let answered = answer(&api, &arguments);
                asked.borrow_mut().push((api, arguments));
                answered
            }
            HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
            HostRequest::Presentation {
                operation: PresentationOperation::ReadActions { cursor },
                ..
            } => Ok(json!(read_actions(&played.borrow(), cursor))),
            HostRequest::Presentation {
                operation: PresentationOperation::Execute { message },
                ..
            } => presented.borrow_mut().answer(&message).map(|result| json!(result)),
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

    /// Control whether `TryFindElement` finds elements or reports not mounted yet.
    pub(crate) fn set_ready(&self, ready: bool) {
        self.shown.borrow_mut().ready = ready;
    }

    /// Advance the document instance returned by `TryGetDocumentInstance`.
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
    let presentation = with_panel_gui(EditorGui::presentation)
        .unwrap()
        .expect("the panel window has mounted its canvas");
    task(&mut PanelHost {
        document,
        presentation: &presentation,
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

/// An action message: what an element did, and what it reports.
pub(crate) struct Action(Vec<u8>);

impl Action {
    /// The text of the element `id` changed to `text`.
    pub(crate) fn typed(id: &str, text: &str) -> Self {
        let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
        let text = writer.push_str(text).unwrap();
        let payload = UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(text)));
        let event = action_event(&mut writer, 0, UIEventKey::input(UIPropertyId::TEXT), id, payload);
        Self::of(writer, event)
    }

    /// The element `id` was clicked.
    pub(crate) fn clicked(id: &str) -> Self {
        let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
        let event = pointer(&mut writer, 0, UIEventId::Click.at(UIEventPhase::End), id);
        Self::of(writer, event)
    }

    fn of(mut writer: UIMessageWriter, event: UIActionEvent) -> Self {
        let events = writer.push_list(&[event]).unwrap();
        let bytes = writer
            .finish(&UIActionBatch {
                first_cursor: UIActionCursor::new(0),
                next_cursor: UIActionCursor::new(1),
                error: UIOptionActionReadError::none(),
                events,
            })
            .unwrap();
        Self(bytes)
    }

    /// The action as a panel receives it.
    pub(crate) fn event(&self) -> presentation::UIActionEvent<'_> {
        let message = UIMessage::parse(&self.0).unwrap();
        let batch = message.root::<UIActionBatch>().unwrap();
        let event = message.list(batch.events).unwrap().remove(0);
        presentation::UIActionEvent { event, message }
    }
}

/// The actions from `cursor` on, as the editor's action stream answers a read.
fn read_actions(actions: &[QueuedAction], cursor: u64) -> Vec<u8> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
    let events: Vec<_> = (cursor..)
        .zip(actions.iter().skip(usize::try_from(cursor).unwrap()))
        .map(|(sequence, entry)| match entry {
            QueuedAction::Pointer(event, id) => pointer(&mut writer, sequence, *event, id),
            QueuedAction::Text(id, text) => {
                let text = writer.push_str(text).unwrap();
                let payload = UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(text)));
                action_event(
                    &mut writer,
                    sequence,
                    UIEventKey::input(UIPropertyId::TEXT),
                    id,
                    payload,
                )
            }
        })
        .collect();
    let events = writer.push_list(&events).unwrap();
    writer
        .finish(&UIActionBatch {
            first_cursor: UIActionCursor::new(cursor),
            next_cursor: UIActionCursor::new(actions.len() as u64),
            error: UIOptionActionReadError::none(),
            events,
        })
        .unwrap()
}

/// A primary mouse button's `event` on the element `id`.
fn pointer(writer: &mut UIMessageWriter, sequence: u64, event: UIEventKey, id: &str) -> UIActionEvent {
    let facts = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UIUnitScalar::ONE,
        click_count: 1,
    };
    let payload = UIActionPayload::new(UIActionPayloadData::Pointer(facts));
    action_event(writer, sequence, event, id, payload)
}

fn action_event(
    writer: &mut UIMessageWriter,
    sequence: u64,
    event: UIEventKey,
    id: &str,
    payload: UIActionPayload,
) -> UIActionEvent {
    let mut action = UIActionEvent::new(
        1,
        sequence,
        1,
        UIElementId::new(1, 1),
        event,
        UIActionModifiers::EMPTY,
        payload,
    )
    .unwrap();
    action.authored_id = writer.push_str(id).unwrap();
    action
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
            api::ASSETS_EDITOR_ASSETS_READ_BYTES => by_id
                .map(|at| json!(encode(assets[at].text.as_bytes())))
                .ok_or_else(missing),
            api::ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION => by_id
                .map(|at| json!(format!("r{}", assets[at].revision)))
                .ok_or_else(missing),
            api::ASSETS_EDITOR_ASSETS_WRITE_BYTES => by_path
                .map(|at| {
                    let asset = &mut assets[at];
                    asset.text = String::from_utf8(decode(arguments["bytes"].as_str().unwrap_or_default())).unwrap();
                    asset.revision += 1;
                    json!(asset.id)
                })
                .ok_or_else(missing),
            api::ASSETS_EDITOR_ASSETS_GET_ASSET => Ok(by_id.map_or(Value::Null, |at| assets[at].info())),
            api::ASSETS_EDITOR_ASSETS_GET_ASSET_AT_PATH => Ok(by_path.map_or(Value::Null, |at| assets[at].info())),
            api::ASSETS_EDITOR_ASSETS_SEARCH => {
                Ok(json!({ "assets": assets.iter().map(Asset::info).collect::<Vec<_>>() }))
            }
            api::SETTINGS_SETTINGS_PAGE_GET_REVISION => Ok(json!("r1")),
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
