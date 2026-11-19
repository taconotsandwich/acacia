use crate::{
    EditorContext, EditorWindow, WindowHandle,
    native::{HostRequest, PresentationOperation},
};
use acacia_ui_api::{
    UiActionBatch, UiActionCursor, UiActionEvent, UiActionReadErrorData, UiCommandCanvas,
    UiCommandError, UiCommandFindElement, UiCommandId, UiCommandResultValueData,
    UiCommandTargetValue, UiDirectResult, UiElementId, UiMessage, UiMessageRootKind,
    UiMessageWriter, UiPresentationCommand, UiPresentationCommandData, UiPropertyId,
    UiPropertyValue, UiPropertyValueData,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod owner;
mod records;
mod writes;
pub(crate) use owner::GuiOwner;
#[doc(hidden)]
pub use owner::Surface;
pub use records::{
    BindingWrite, CollectionChange, CollectionField, CollectionKey, CollectionRecord,
    PresentationValue, StyleValue,
};

type ClearActions = Rc<dyn Fn() -> Vec<String>>;

#[doc(hidden)]
#[derive(Default)]
pub struct GuiState {
    pub(crate) document: RefCell<Option<String>>,
    pub(crate) canvas: Cell<u64>,
    /// Where this reader is in its canvas's action stream, once it has read.
    pub(crate) cursor: Cell<Option<u64>>,
    clear: RefCell<Option<ClearActions>>,
}
impl GuiState {
    pub(crate) fn clear(&self) -> Vec<String> {
        let clear = self.clear.borrow_mut().take();
        self.canvas.set(0);
        clear.map_or_else(Vec::new, |clear| clear())
    }
}

/// The action and its validated arena, borrowed for this callback.
#[derive(Clone, Copy)]
pub struct UiAction<'a> {
    pub event: UiActionEvent,
    pub message: UiMessage<'a>,
}
impl UiAction<'_> {
    pub fn authored_id(&self) -> Result<&str, String> {
        self.message
            .string(self.event.authored_id)
            .map_err(|error| error.to_string())
    }
}

type ActionHandler<T> = Rc<dyn Fn(&mut T, &EditorGui<T>, UiAction<'_>) -> Result<(), String>>;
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
    pub(crate) fn check(&self) -> Result<(), String> {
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
                    crate::session::catch_callback(|| {
                        drop(handler);
                        Ok(())
                    })
                    .err()
                })
                .collect()
        }));
        Self {
            owner,
            state,
            handlers,
        }
    }
    pub fn presentation(&self) -> Result<UiPresentation, String> {
        self.owner.check()?;
        let canvas = self.state.canvas.get();
        if canvas == 0 {
            return Err("The editor UI canvas has not been mounted yet".into());
        }
        Ok(UiPresentation {
            owner: self.owner.clone(),
            state: self.state.clone(),
            canvas,
            last_error: Rc::new(Cell::new(None)),
        })
    }
    /// Show the UI document at `path`: a project-relative path, or
    /// `package://<package>/<path>` for a document an engine package's editor
    /// embeds.
    pub fn load(&self, path: &str) -> Result<(), String> {
        self.owner.check()?;
        if !is_project_relative(path)
            && acacia_script_manifest::editor::package_asset_path(path).is_none()
        {
            return Err(
                "Editor UI documents must use a project-relative path or package://<package>/<path>, separated by '/'".into(),
            );
        }
        *self.state.document.borrow_mut() = Some(path.into());
        Ok(())
    }
    pub fn on_action(
        &self,
        element: &str,
        handler: impl Fn(&mut T, &EditorGui<T>, UiAction<'_>) -> Result<(), String> + 'static,
    ) -> Result<(), String> {
        self.owner.check()?;
        if element.trim().is_empty() {
            return Err("An action element id must not be empty".into());
        }
        self.handlers
            .borrow_mut()
            .push((element.into(), Rc::new(handler)));
        Ok(())
    }
    pub fn request_repaint(&self) -> Result<(), String> {
        self.owner.repaint()
    }
    pub(crate) fn dispatch(&self, window: &mut T, action: UiAction<'_>) -> Result<(), String> {
        self.owner.check()?;
        let id = action.authored_id()?;
        let handlers: Vec<_> = self
            .handlers
            .borrow()
            .iter()
            .filter(|(element, _)| element == id)
            .map(|(_, handler)| handler.clone())
            .collect();
        for handler in handlers {
            self.owner.check()?;
            let result = crate::session::catch_callback(|| handler(window, self, action));
            let dropped = crate::session::catch_callback(|| {
                drop(handler);
                Ok(())
            });
            result?;
            dropped?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct UiPresentation {
    owner: GuiOwner,
    state: Rc<GuiState>,
    canvas: u64,
    last_error: Rc<Cell<Option<UiCommandError>>>,
}

impl<T: EditorWindow> EditorGui<T> {
    pub fn window(&self) -> &WindowHandle {
        match &self.owner {
            GuiOwner::Window(window) => window,
            GuiOwner::Surface(_) => panic!("This GUI belongs to a panel, not a window"),
        }
    }
}

impl UiPresentation {
    fn reach(&self, operation: PresentationOperation) -> Result<serde_json::Value, String> {
        self.owner.check()?;
        if self.state.canvas.get() != self.canvas {
            return Err("The editor UI presentation has been remounted".into());
        }
        EditorContext::current()?.transport(HostRequest::Presentation {
            owner: self.owner.target(),
            instance: self.owner.instance(),
            canvas: self.canvas,
            operation,
        })
    }
    pub fn last_command_error(&self) -> Option<UiCommandError> {
        self.last_error.get()
    }
    /// Execute the canonical UI command surface. The existing proxy answers
    /// forwarded lookups, records writes, and refuses live reads whole.
    pub fn execute(&self, message: &[u8]) -> Result<Vec<u8>, String> {
        UiMessage::parse(message)
            .and_then(|message| message.presentation_commands())
            .map_err(|error| error.to_string())?;
        serde_json::from_value(self.reach(PresentationOperation::Execute {
            message: message.to_vec(),
        })?)
        .map_err(|error| error.to_string())
    }
    pub fn read_actions(&self, cursor: UiActionCursor) -> Result<Vec<u8>, String> {
        serde_json::from_value(self.reach(PresentationOperation::ReadActions {
            cursor: cursor.get(),
        })?)
        .map_err(|error| error.to_string())
    }
    fn command(
        &self,
        build: impl FnOnce(&mut UiMessageWriter) -> Result<UiPresentationCommandData, String>,
    ) -> Result<Option<UiCommandResultValueData>, String> {
        let mut writer = UiMessageWriter::new(UiMessageRootKind::PresentationCommands);
        let command = UiPresentationCommand::new(build(&mut writer)?);
        let commands = writer
            .push_list(&[command])
            .map_err(|error| error.to_string())?;
        let bytes = writer
            .finish(&acacia_ui_api::UiPresentationCommands {
                producing_frame: 0,
                commands,
            })
            .map_err(|error| error.to_string())?;
        let result = self.execute(&bytes)?;
        let message = UiMessage::parse(&result).map_err(|error| error.to_string())?;
        let root = message
            .root::<UiDirectResult>()
            .map_err(|error| error.to_string())?;
        let results = message
            .list(root.results)
            .map_err(|error| error.to_string())?;
        let result = results.first().ok_or("Missing UI command result")?;
        self.last_error.set(result.error.get());
        if result.error.get().is_some() {
            return Ok(None);
        }
        result
            .value
            .data()
            .map(Some)
            .map_err(|error| error.to_string())
    }
    pub fn document_instance(&self) -> Result<Option<acacia_ui_api::UiDocumentInstanceId>, String> {
        match self.command(|_| {
            Ok(UiPresentationCommandData::TryGetDocumentInstance(
                UiCommandCanvas {
                    command: UiCommandId::new(1),
                    canvas: self.canvas,
                },
            ))
        })? {
            Some(UiCommandResultValueData::DocumentInstance(instance)) => Ok(Some(instance)),
            None => Ok(None),
            _ => Err("Invalid document instance result".into()),
        }
    }
    pub fn is_mounted(&self) -> Result<bool, String> {
        Ok(self.document_instance()?.is_some())
    }
    pub fn find_element(&self, id: &str) -> Result<Option<UiElementId>, String> {
        if id.trim().is_empty() {
            return Err("An element id must not be empty".into());
        }
        let Some(document_instance) = self.document_instance()? else {
            return Ok(None);
        };
        match self.command(|writer| {
            Ok(UiPresentationCommandData::TryFindElement(
                UiCommandFindElement {
                    command: UiCommandId::new(1),
                    document_instance,
                    authored_id: writer.push_str(id).map_err(|error| error.to_string())?,
                },
            ))
        })? {
            Some(UiCommandResultValueData::Element(element)) => Ok(Some(element)),
            None => Ok(None),
            _ => Err("Invalid element result".into()),
        }
    }
    pub fn set_text(&self, element: UiElementId, text: &str) -> Result<bool, String> {
        self.command(|writer| {
            let text = writer.push_str(text).map_err(|error| error.to_string())?;
            Ok(UiPresentationCommandData::TrySet(UiCommandTargetValue {
                command: UiCommandId::new(1),
                element,
                property: UiPropertyId::TEXT,
                value: UiPropertyValue::new(UiPropertyValueData::String(text)),
            }))
        })
        .map(|value| value.is_some())
    }
}

/// Hand a reader the actions it has not had yet, in order, for as long as
/// `live` holds. Answers what went wrong, for the reader's owner to report.
pub(crate) fn read_actions(
    state: &GuiState,
    read: impl Fn(u64) -> Result<Vec<u8>, String>,
    live: impl Fn() -> bool,
    mut deliver: impl FnMut(UiAction<'_>) -> Result<(), String>,
) -> Vec<String> {
    let mut failures = Vec::new();
    let reading: Result<(), String> = (|| {
        let bytes = unread_actions(state, &read, &mut failures)?;
        let (cursor, events) = actions(&bytes)?;
        // The cursor is already past the whole batch, so an action skipped
        // here is never read again: a failed handler answers for itself only.
        state.cursor.set(Some(cursor));
        for action in events {
            if !live() {
                break;
            }
            failures.extend(deliver(action).err());
        }
        Ok(())
    })();
    failures.extend(reading.err());
    failures
}

/// The read a reader acts on. One the stream outran is told what it lost and
/// resumes at the oldest action still held. One that has not read yet lost
/// nothing: what the stream retired was never its own, so it joins at the end.
fn unread_actions(
    state: &GuiState,
    read: &impl Fn(u64) -> Result<Vec<u8>, String>,
    failures: &mut Vec<String>,
) -> Result<Vec<u8>, String> {
    let position = state.cursor.get();
    let bytes = read(position.unwrap_or(0))?;
    let (_, batch) = action_batch(&bytes)?;
    let Some(error) = batch.error.get() else {
        return Ok(bytes);
    };
    match error.data().map_err(|error| error.to_string())? {
        UiActionReadErrorData::InvalidCursor => failures.push(format!(
            "The action stream never issued cursor {}",
            position.unwrap_or(0)
        )),
        UiActionReadErrorData::CursorOverrun(overrun) => {
            if let Some(position) = position {
                let oldest = overrun.oldest_available.get();
                failures.push(format!(
                    "The action stream retired actions {position} to {oldest} before they were read"
                ));
                return read(oldest);
            }
        }
    }
    Ok(bytes)
}

fn action_batch(bytes: &[u8]) -> Result<(UiMessage<'_>, UiActionBatch), String> {
    let message = UiMessage::parse(bytes).map_err(|error| error.to_string())?;
    if message.header().root_kind != UiMessageRootKind::ActionBatch {
        return Err("Expected an action batch".into());
    }
    let batch = message
        .root::<UiActionBatch>()
        .map_err(|error| error.to_string())?;
    Ok((message, batch))
}

fn actions(bytes: &[u8]) -> Result<(u64, Vec<UiAction<'_>>), String> {
    let (message, batch) = action_batch(bytes)?;
    let events = message
        .list(batch.events)
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|event| UiAction { event, message })
        .collect();
    Ok((batch.next_cursor.get(), events))
}

/// A project-relative path: '/'-separated, with no empty, `.` or `..`
/// segment.
fn is_project_relative(path: &str) -> bool {
    !path.trim().is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}
