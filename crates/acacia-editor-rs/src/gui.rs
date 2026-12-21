use crate::{
    EditorContext, EditorContextError, EditorGuiError, EditorSessionError, EditorWindow, WindowHandle,
    native::{HostRequest, PresentationOperation, PresentationUIEvent},
};
use acacia_core::Entity;
use acacia_ui_api::{
    AbiDecodeError, UICommandCanvas, UICommandError, UICommandFindElement, UICommandId, UICommandResultValueData,
    UICommandTargetValue, UIDirectResult, UIEvent, UIMessage, UIMessageRootKind, UIMessageWriter,
    UIPresentationCommand, UIPresentationCommandData, UIPropertyId, UIPropertyValue, UIPropertyValueData,
    presentation::UIPresentationEncodeError,
};
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
};

mod owner;
mod writes;
pub(crate) use owner::GuiOwner;
#[doc(hidden)]
pub use owner::Surface;

pub(crate) fn entity_to_wire(entity: Entity) -> u64 {
    if entity == Entity::PLACEHOLDER {
        0
    } else {
        ((entity.generation() as u64) << 32) | (entity.index() as u64)
    }
}

pub(crate) fn wire_to_entity(bits: u64) -> Entity {
    if bits == 0 {
        Entity::PLACEHOLDER
    } else {
        Entity::new(bits as u32, (bits >> 32) as u32)
    }
}

/// Why reading GUI UI events from the host failed.
#[derive(Debug)]
pub(crate) enum EventReadError {
    EditorContext(EditorContextError),
    DecodeResponse(serde_json::Error),
    AbiDecode(AbiDecodeError),
}

impl fmt::Display for EventReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::DecodeResponse(error) => fmt::Display::fmt(error, f),
            Self::AbiDecode(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for EventReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::DecodeResponse(error) => Some(error),
            Self::AbiDecode(error) => Some(error),
        }
    }
}

impl From<EditorContextError> for EventReadError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<serde_json::Error> for EventReadError {
    fn from(error: serde_json::Error) -> Self {
        Self::DecodeResponse(error)
    }
}

impl From<AbiDecodeError> for EventReadError {
    fn from(error: AbiDecodeError) -> Self {
        Self::AbiDecode(error)
    }
}

/// Why a [`UIPresentation`] command or query failed.
#[derive(Debug)]
pub enum UIPresentationError {
    EditorGui(EditorGuiError),
    Remounted,
    EditorContext(EditorContextError),
    AbiDecode(AbiDecodeError),
    Encode(UIPresentationEncodeError),
    DecodeResponse(serde_json::Error),
    MissingCommandResult,
    InvalidDocumentInstanceResult,
    InvalidElementResult,
    EmptyElementId,
    EmptyStateName,
    UnresolvedState,
    NonFiniteNumber,
}

impl fmt::Display for UIPresentationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorGui(error) => fmt::Display::fmt(error, f),
            Self::Remounted => f.write_str("The editor UI presentation has been remounted"),
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::AbiDecode(error) => fmt::Display::fmt(error, f),
            Self::Encode(error) => fmt::Display::fmt(error, f),
            Self::DecodeResponse(error) => fmt::Display::fmt(error, f),
            Self::MissingCommandResult => f.write_str("Missing UI command result"),
            Self::InvalidDocumentInstanceResult => f.write_str("Invalid document instance result"),
            Self::InvalidElementResult => f.write_str("Invalid element result"),
            Self::EmptyElementId => f.write_str("An element id must not be empty"),
            Self::EmptyStateName => f.write_str("A custom state name must not be empty"),
            Self::UnresolvedState => f.write_str("Failed to resolve the UI custom state"),
            Self::NonFiniteNumber => f.write_str("A UI numeric value must be finite"),
        }
    }
}

impl std::error::Error for UIPresentationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorGui(error) => Some(error),
            Self::EditorContext(error) => Some(error),
            Self::AbiDecode(error) => Some(error),
            Self::Encode(error) => Some(error),
            Self::DecodeResponse(error) => Some(error),
            Self::Remounted
            | Self::MissingCommandResult
            | Self::InvalidDocumentInstanceResult
            | Self::InvalidElementResult
            | Self::EmptyElementId
            | Self::EmptyStateName
            | Self::UnresolvedState
            | Self::NonFiniteNumber => None,
        }
    }
}

impl From<EditorGuiError> for UIPresentationError {
    fn from(error: EditorGuiError) -> Self {
        Self::EditorGui(error)
    }
}

impl From<EditorContextError> for UIPresentationError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<AbiDecodeError> for UIPresentationError {
    fn from(error: AbiDecodeError) -> Self {
        Self::AbiDecode(error)
    }
}

impl From<UIPresentationEncodeError> for UIPresentationError {
    fn from(error: UIPresentationEncodeError) -> Self {
        Self::Encode(error)
    }
}

type ClearActions = Rc<dyn Fn() -> Vec<String>>;

#[doc(hidden)]
#[derive(Default)]
pub struct GuiState {
    pub(crate) document: RefCell<Option<String>>,
    pub(crate) canvas: Cell<u64>,
    clear: RefCell<Option<ClearActions>>,
}
impl GuiState {
    pub(crate) fn clear(&self) -> Vec<String> {
        let clear = self.clear.borrow_mut().take();
        self.canvas.set(0);
        clear.map_or_else(Vec::new, |clear| clear())
    }
}

type ActionHandler<T> =
    Rc<dyn Fn(&mut T, &EditorGui<T>, &UIEvent) -> Result<(), Box<dyn std::error::Error + Send + Sync>>>;
type Handlers<T> = Rc<RefCell<Vec<(String, ActionHandler<T>)>>>;

pub struct EditorGui<T: 'static> {
    owner: GuiOwner,
    state: Rc<GuiState>,
    handlers: Handlers<T>,
}
impl<T: 'static> Clone for EditorGui<T> {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
            state: self.state.clone(),
            handlers: self.handlers.clone(),
        }
    }
}
impl<T: 'static> EditorGui<T> {
    pub(crate) fn check(&self) -> Result<(), EditorGuiError> {
        self.owner.check()
    }
    pub(crate) fn new(window: WindowHandle, state: Rc<GuiState>) -> Self {
        Self::for_owner(GuiOwner::Window(window), state)
    }
    pub(crate) fn for_owner(owner: GuiOwner, state: Rc<GuiState>) -> Self {
        let handlers: Handlers<T> = Default::default();
        let weak = Rc::downgrade(&handlers);
        *state.clear.borrow_mut() = Some(Rc::new(move || {
            let Some(handlers) = weak.upgrade() else {
                return vec![];
            };
            let old = std::mem::take(&mut *handlers.borrow_mut());
            old.into_iter()
                .filter_map(|handler| {
                    crate::session::catch_callback(|| drop(handler))
                        .err()
                        .map(|panic| panic.0)
                })
                .collect()
        }));
        Self { owner, state, handlers }
    }
    /// The presentation of the canvas the editor mounted for this GUI, or
    /// `None` while no canvas is mounted: a window updates before its first
    /// canvas mounts, and again after a remount clears the old one. `Err` is a
    /// real failure, such as a GUI whose owner has retired.
    pub fn presentation(&self) -> Result<Option<UIPresentation>, EditorGuiError> {
        self.owner.check()?;
        let canvas = self.state.canvas.get();
        if canvas == 0 {
            return Ok(None);
        }
        Ok(Some(UIPresentation {
            owner: self.owner.clone(),
            state: self.state.clone(),
            canvas,
            last_error: Rc::new(Cell::new(None)),
        }))
    }
    /// Show the UI document at `path`: a project-relative path, or
    /// `package://<package>/<path>` for a document an engine package's editor
    /// embeds.
    pub fn load(&self, path: &str) -> Result<(), EditorGuiError> {
        self.owner.check()?;
        if !is_project_relative(path) && acacia_script_manifest::editor::package_asset_path(path).is_none() {
            return Err(EditorGuiError::InvalidDocumentPath);
        }
        *self.state.document.borrow_mut() = Some(path.into());
        Ok(())
    }
    pub fn on_action<F>(&self, element: &str, handler: F) -> Result<(), EditorGuiError>
    where
        F: Fn(&mut T, &EditorGui<T>, &UIEvent) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + 'static,
    {
        self.owner.check()?;
        if element.trim().is_empty() {
            return Err(EditorGuiError::EmptyActionElementId);
        }
        self.handlers.borrow_mut().push((element.into(), Rc::new(handler)));
        Ok(())
    }
    pub fn request_repaint(&self) -> Result<(), EditorGuiError> {
        self.owner.repaint()
    }
    pub(crate) fn dispatch(&self, window: &mut T, event: &UIEvent) -> Result<(), EditorSessionError> {
        self.owner.check()?;
        let id = event.authored_id();
        let handlers: Vec<_> = self
            .handlers
            .borrow()
            .iter()
            .filter(|(element, _)| element == id)
            .map(|(_, handler)| handler.clone())
            .collect();
        for handler in handlers {
            self.owner.check()?;
            let result = crate::session::catch_panic(
                || handler(window, self, event).map_err(EditorSessionError::Callback),
                EditorSessionError::CallbackPanicked,
            );
            let dropped = crate::session::catch_callback(|| drop(handler)).map_err(EditorSessionError::from);
            result?;
            dropped?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct UIPresentation {
    owner: GuiOwner,
    state: Rc<GuiState>,
    canvas: u64,
    last_error: Rc<Cell<Option<UICommandError>>>,
}

impl<T: EditorWindow> EditorGui<T> {
    pub fn window(&self) -> &WindowHandle {
        match &self.owner {
            GuiOwner::Window(window) => window,
            GuiOwner::Surface(_) => panic!("This GUI belongs to a panel, not a window"),
        }
    }
}

impl UIPresentation {
    fn reach(&self, operation: PresentationOperation) -> Result<serde_json::Value, UIPresentationError> {
        self.owner.check()?;
        if self.state.canvas.get() != self.canvas {
            return Err(UIPresentationError::Remounted);
        }
        Ok(EditorContext::current()?.transport(HostRequest::Presentation {
            owner: self.owner.target(),
            instance: self.owner.instance(),
            canvas: self.canvas,
            operation,
        })?)
    }
    pub fn last_command_error(&self) -> Option<UICommandError> {
        self.last_error.get()
    }
    /// Execute the canonical UI command surface. The existing proxy answers
    /// forwarded lookups, records writes, and refuses live reads whole.
    pub fn execute(&self, message: &[u8]) -> Result<Vec<u8>, UIPresentationError> {
        UIMessage::parse(message).and_then(|message| message.presentation_commands())?;
        serde_json::from_value(self.reach(PresentationOperation::Execute {
            message: message.to_vec(),
        })?)
        .map_err(UIPresentationError::DecodeResponse)
    }
    fn command(
        &self,
        build: impl FnOnce(&mut UIMessageWriter) -> Result<UIPresentationCommandData, UIPresentationError>,
    ) -> Result<Option<UICommandResultValueData>, UIPresentationError> {
        let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
        let command = UIPresentationCommand::new(build(&mut writer)?);
        let commands = writer.push_list(&[command])?;
        let bytes = writer.finish(&acacia_ui_api::UIPresentationCommands {
            producing_frame: 0,
            commands,
        })?;
        let result = self.execute(&bytes)?;
        let message = UIMessage::parse(&result)?;
        let root = message.root::<UIDirectResult>()?;
        let results = message.list(root.results)?;
        let result = results.first().ok_or(UIPresentationError::MissingCommandResult)?;
        self.last_error.set(result.error.get());
        if result.error.get().is_some() {
            return Ok(None);
        }
        Ok(Some(result.value.data()?))
    }
    pub fn document_instance(&self) -> Result<Option<acacia_ui_api::UIDocumentInstanceId>, UIPresentationError> {
        match self.command(|_| {
            Ok(UIPresentationCommandData::TryGetDocumentInstance(UICommandCanvas {
                command: UICommandId::new(1),
                canvas: self.canvas,
            }))
        })? {
            Some(UICommandResultValueData::DocumentInstance(instance)) => Ok(Some(instance)),
            None => Ok(None),
            _ => Err(UIPresentationError::InvalidDocumentInstanceResult),
        }
    }
    pub fn is_mounted(&self) -> Result<bool, UIPresentationError> {
        Ok(self.document_instance()?.is_some())
    }
    pub fn find_element(&self, id: &str) -> Result<Option<Entity>, UIPresentationError> {
        if id.trim().is_empty() {
            return Err(UIPresentationError::EmptyElementId);
        }
        let Some(document_instance) = self.document_instance()? else {
            return Ok(None);
        };
        match self.command(|writer| {
            Ok(UIPresentationCommandData::TryFindElement(UICommandFindElement {
                command: UICommandId::new(1),
                document_instance,
                authored_id: writer.push_str(id)?,
            }))
        })? {
            Some(UICommandResultValueData::Element(bits)) => Ok(Some(wire_to_entity(bits))),
            None => Ok(None),
            _ => Err(UIPresentationError::InvalidElementResult),
        }
    }
    pub fn set_text(&self, element: Entity, text: &str) -> Result<bool, UIPresentationError> {
        self.command(|writer| {
            let text = writer.push_str(text)?;
            Ok(UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(1),
                element: entity_to_wire(element),
                property: UIPropertyId::TEXT,
                value: UIPropertyValue::new(UIPropertyValueData::String(text)),
            }))
        })
        .map(|value| value.is_some())
    }
}

/// Drain and deliver pending UI events for `canvas` in order for as long as
/// `live` holds. Answers what went wrong, for the reader's owner to report.
pub(crate) fn take_events(
    canvas: u64,
    take: impl Fn() -> Result<Vec<PresentationUIEvent>, EventReadError>,
    live: impl Fn() -> bool,
    mut deliver: impl FnMut(&UIEvent) -> Result<(), EditorSessionError>,
) -> Vec<String> {
    let mut failures = Vec::new();
    let entity = Entity::new(canvas as u32, (canvas >> 32) as u32);
    let reading: Result<(), EventReadError> = (|| {
        let items = take()?;
        let mut decoded = Vec::with_capacity(items.len());
        for item in items {
            decoded.push(UIEvent::from_wire_bytes(entity, &item.wire, item.frame, item.sequence)?);
        }
        for event in &decoded {
            if !live() {
                break;
            }
            if let Err(error) = deliver(event) {
                failures.push(error.to_string());
            }
        }
        Ok(())
    })();
    if let Err(error) = reading {
        failures.push(error.to_string());
    }
    failures
}

/// A project-relative path: '/'-separated, with no empty, `.` or `..`
/// segment.
fn is_project_relative(path: &str) -> bool {
    !path.trim().is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}
