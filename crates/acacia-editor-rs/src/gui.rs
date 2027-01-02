use crate::{
    EditorContext, EditorContextError, EditorGuiError, EditorSessionError, EditorWindow, WindowHandle,
    native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent},
};
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ui_api::{UICommandError, UIDocumentInstanceId, UIEvent};
use std::{
    cell::{Cell, RefCell},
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
#[derive(Debug, thiserror::Error)]
pub(crate) enum EventReadError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("{0}")]
    DecodeResponse(#[from] serde_json::Error),
}

/// Why an editor [`Document`] or [`Element`] operation failed.
#[derive(Debug, thiserror::Error)]
pub enum EditorDomError {
    #[error("{0}")]
    EditorGui(#[from] EditorGuiError),
    #[error("The editor UI document has been remounted")]
    Remounted,
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("{0}")]
    DecodeResponse(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("An element id must not be empty")]
    EmptyElementId,
    #[error("A custom state name must not be empty")]
    EmptyStateName,
    #[error("Failed to resolve the UI custom state")]
    UnresolvedState,
    #[error("A UI numeric value must be finite")]
    NonFiniteNumber,
    #[error("{0}")]
    UICommand(#[from] UICommandError),
}

impl EditorDomError {
    pub(crate) fn from_decode_response(error: serde_json::Error) -> Self {
        Self::DecodeResponse(Box::new(error))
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
type MountedHandler<T> =
    Rc<dyn Fn(&mut T, &EditorGui<T>, &Document) -> Result<(), Box<dyn std::error::Error + Send + Sync>>>;
type MountedHandlers<T> = Rc<RefCell<Vec<MountedHandler<T>>>>;

pub struct EditorGui<T: 'static> {
    owner: GuiOwner,
    state: Rc<GuiState>,
    handlers: Handlers<T>,
    mounted: MountedHandlers<T>,
}
impl<T: 'static> Clone for EditorGui<T> {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
            state: self.state.clone(),
            handlers: self.handlers.clone(),
            mounted: self.mounted.clone(),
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
        let mounted: MountedHandlers<T> = Default::default();
        let weak_handlers = Rc::downgrade(&handlers);
        let weak_mounted = Rc::downgrade(&mounted);
        *state.clear.borrow_mut() = Some(Rc::new(move || {
            let mut panics = Vec::new();
            if let Some(handlers) = weak_handlers.upgrade() {
                let old = std::mem::take(&mut *handlers.borrow_mut());
                panics.extend(old.into_iter().filter_map(|handler| {
                    crate::session::catch_callback(|| drop(handler))
                        .err()
                        .map(|panic| panic.0)
                }));
            }
            if let Some(mounted) = weak_mounted.upgrade() {
                let old = std::mem::take(&mut *mounted.borrow_mut());
                panics.extend(old.into_iter().filter_map(|handler| {
                    crate::session::catch_callback(|| drop(handler))
                        .err()
                        .map(|panic| panic.0)
                }));
            }
            panics
        }));
        Self {
            owner,
            state,
            handlers,
            mounted,
        }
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
    /// Register `handler` to run whenever a new UI canvas mounts for this GUI
    /// (on the first mount, and again after a remount).
    pub fn on_mounted<F>(&self, handler: F) -> Result<(), EditorGuiError>
    where
        F: Fn(&mut T, &EditorGui<T>, &Document) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + 'static,
    {
        self.owner.check()?;
        self.mounted.borrow_mut().push(Rc::new(handler));
        Ok(())
    }
    pub fn request_repaint(&self) -> Result<(), EditorGuiError> {
        self.owner.repaint()
    }
    pub(crate) fn notify_mounted(&self, window: &mut T) -> Result<(), EditorSessionError> {
        self.owner.check()?;
        let handlers: Vec<_> = self.mounted.borrow().iter().cloned().collect();
        if handlers.is_empty() {
            return Ok(());
        }
        let Some(document) = self.document()? else {
            return Ok(());
        };
        for handler in handlers {
            self.owner.check()?;
            let result = crate::session::catch_panic(
                || handler(window, self, &document).map_err(EditorSessionError::Callback),
                EditorSessionError::CallbackPanicked,
            );
            let dropped = crate::session::catch_callback(|| drop(handler)).map_err(EditorSessionError::from);
            result?;
            dropped?;
        }
        Ok(())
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
    /// The window this GUI belongs to; `NoWindow` when a panel's surface
    /// owns it instead.
    pub fn window(&self) -> Result<&WindowHandle, EditorGuiError> {
        match &self.owner {
            GuiOwner::Window(window) => Ok(window),
            GuiOwner::Surface(_) => Err(EditorGuiError::NoWindow),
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

    /// Queue `op` for the main thread, or answer why it cannot take it.
    pub(crate) fn apply(&self, op: EditorDomOp) -> Result<(), EditorDomError> {
        let queued: Result<(), UICommandError> =
            serde_json::from_value(self.reach(PresentationOperation::Apply { op })?)
                .map_err(EditorDomError::from_decode_response)?;
        Ok(queued?)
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
    pub fn clear_focus(&self) -> Result<(), EditorDomError> {
        self.apply(EditorDomOp::ClearFocus { canvas: self.canvas })
    }
}

/// Drain and deliver pending UI events for `canvas` in order for as long as
/// `live` holds. An event that cannot be read is left out and the rest are
/// still delivered. Answers what went wrong, for the reader's owner to report.
pub(crate) fn take_events(
    canvas: u64,
    take: impl Fn() -> Result<Vec<PresentationUIEvent>, EventReadError>,
    live: impl Fn() -> bool,
    mut deliver: impl FnMut(&UIEvent) -> Result<(), EditorSessionError>,
) -> Vec<String> {
    let items = match take() {
        Ok(items) => items,
        Err(error) => return vec![error.to_string()],
    };
    let mut failures = Vec::new();
    for item in items {
        if !live() {
            break;
        }
        match item.decode(canvas) {
            Ok(event) => failures.extend(deliver(&event).err().map(|error| error.to_string())),
            Err(error) => failures.push(format!(
                "UI event {} of frame {} could not be read: {error}",
                item.sequence, item.frame
            )),
        }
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
