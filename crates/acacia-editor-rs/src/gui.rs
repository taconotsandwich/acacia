use crate::{
    EditorContext, EditorContextError, EditorGuiError, EditorSessionError, EditorWindow, WindowHandle,
    native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent},
};
use acacia_core::Entity;
use acacia_ui_api::{UICodecError, UIDocumentInstanceId, UIEvent};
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
pub use writes::{CssStyleDeclaration, DomTokenList, Element};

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
    Codec(UICodecError),
}

impl fmt::Display for EventReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::DecodeResponse(error) => fmt::Display::fmt(error, f),
            Self::Codec(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for EventReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::DecodeResponse(error) => Some(error),
            Self::Codec(error) => Some(error),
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

impl From<UICodecError> for EventReadError {
    fn from(error: UICodecError) -> Self {
        Self::Codec(error)
    }
}

/// Why an editor [`Document`] or [`Element`] operation failed.
#[derive(Debug)]
pub enum EditorDomError {
    EditorGui(EditorGuiError),
    Remounted,
    EditorContext(EditorContextError),
    DecodeResponse(Box<dyn std::error::Error + Send + Sync>),
    EmptyElementId,
    EmptyStateName,
    UnresolvedState,
    NonFiniteNumber,
}

impl fmt::Display for EditorDomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorGui(error) => fmt::Display::fmt(error, f),
            Self::Remounted => f.write_str("The editor UI document has been remounted"),
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::DecodeResponse(error) => fmt::Display::fmt(error, f),
            Self::EmptyElementId => f.write_str("An element id must not be empty"),
            Self::EmptyStateName => f.write_str("A custom state name must not be empty"),
            Self::UnresolvedState => f.write_str("Failed to resolve the UI custom state"),
            Self::NonFiniteNumber => f.write_str("A UI numeric value must be finite"),
        }
    }
}

impl std::error::Error for EditorDomError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorGui(error) => Some(error),
            Self::EditorContext(error) => Some(error),
            Self::DecodeResponse(error) => Some(error.as_ref()),
            Self::Remounted
            | Self::EmptyElementId
            | Self::EmptyStateName
            | Self::UnresolvedState
            | Self::NonFiniteNumber => None,
        }
    }
}

impl EditorDomError {
    pub(crate) fn from_decode_response(error: serde_json::Error) -> Self {
        Self::DecodeResponse(Box::new(error))
    }
}

impl From<EditorGuiError> for EditorDomError {
    fn from(error: EditorGuiError) -> Self {
        Self::EditorGui(error)
    }
}

impl From<EditorContextError> for EditorDomError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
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
    /// The mounted DOM document for this editor surface, or `None` while no
    /// canvas is mounted: a window updates before its first canvas mounts, and
    /// again after a remount clears the old one. `Err` is a real failure, such
    /// as a GUI whose owner has retired.
    pub fn document(&self) -> Result<Option<Document>, EditorGuiError> {
        self.owner.check()?;
        let canvas = self.state.canvas.get();
        if canvas == 0 {
            return Ok(None);
        }
        Ok(Some(Document {
            owner: self.owner.clone(),
            state: self.state.clone(),
            canvas,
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

/// DOM document view for an editor window, overlay, settings page, or inspector
/// running on the editor session thread.
#[derive(Clone)]
pub struct Document {
    owner: GuiOwner,
    state: Rc<GuiState>,
    canvas: u64,
}

impl<T: EditorWindow> EditorGui<T> {
    pub fn window(&self) -> &WindowHandle {
        match &self.owner {
            GuiOwner::Window(window) => window,
            GuiOwner::Surface(_) => panic!("This GUI belongs to a panel, not a window"),
        }
    }
}

impl Document {
    pub(crate) fn canvas_bits(&self) -> u64 {
        self.canvas
    }

    pub(crate) fn reach(&self, operation: PresentationOperation) -> Result<serde_json::Value, EditorDomError> {
        self.owner.check()?;
        if self.state.canvas.get() != self.canvas {
            return Err(EditorDomError::Remounted);
        }
        Ok(EditorContext::current()?.transport(HostRequest::Presentation {
            owner: self.owner.target(),
            instance: self.owner.instance(),
            canvas: self.canvas,
            operation,
        })?)
    }

    pub(crate) fn apply(&self, op: EditorDomOp) -> Result<bool, EditorDomError> {
        serde_json::from_value(self.reach(PresentationOperation::Apply { op })?)
            .map_err(EditorDomError::from_decode_response)
    }

    /// Mounted document instance identifier, or `None` while unmounted.
    pub fn document_instance(&self) -> Result<Option<UIDocumentInstanceId>, EditorDomError> {
        let raw: Option<u64> = serde_json::from_value(self.reach(PresentationOperation::DocumentInstance)?)
            .map_err(EditorDomError::from_decode_response)?;
        Ok(raw.filter(|&id| id != 0).map(UIDocumentInstanceId::new))
    }

    /// Whether this canvas currently has a mounted UI document.
    pub fn is_mounted(&self) -> Result<bool, EditorDomError> {
        Ok(self.document_instance()?.is_some())
    }

    /// Root element of the mounted document, when mounted.
    pub fn root(&self) -> Result<Option<Element>, EditorDomError> {
        let raw: Option<u64> = serde_json::from_value(self.reach(PresentationOperation::Root)?)
            .map_err(EditorDomError::from_decode_response)?;
        Ok(raw
            .filter(|&bits| bits != 0)
            .map(|bits| Element::new(self.clone(), wire_to_entity(bits))))
    }

    /// Wrap an entity already known to belong to this document.
    pub fn get_element(&self, entity: Entity) -> Result<Option<Element>, EditorDomError> {
        let bits = entity_to_wire(entity);
        if bits == 0 {
            return Ok(None);
        }
        let valid: bool = serde_json::from_value(self.reach(PresentationOperation::GetElement { element: bits })?)
            .map_err(EditorDomError::from_decode_response)?;
        Ok(valid.then(|| Element::new(self.clone(), entity)))
    }

    /// Find an element by its `acacia-id` or HTML `id`.
    pub fn get_element_by_id(&self, id: &str) -> Result<Option<Element>, EditorDomError> {
        if id.trim().is_empty() {
            return Err(EditorDomError::EmptyElementId);
        }
        let raw: Option<u64> =
            serde_json::from_value(self.reach(PresentationOperation::GetElementById { id: id.to_owned() })?)
                .map_err(EditorDomError::from_decode_response)?;
        Ok(raw
            .filter(|&bits| bits != 0)
            .map(|bits| Element::new(self.clone(), wire_to_entity(bits))))
    }

    /// Clear keyboard focus on this canvas.
    pub fn clear_focus(&self) -> Result<bool, EditorDomError> {
        self.apply(EditorDomOp::ClearFocus { canvas: self.canvas })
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
    let reading: Result<(), EventReadError> = (|| {
        let items = take()?;
        let mut decoded = Vec::with_capacity(items.len());
        for item in items {
            decoded.push(item.decode(canvas)?);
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
