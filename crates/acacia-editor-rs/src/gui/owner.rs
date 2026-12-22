use crate::{EditorContext, EditorGuiError, EditorSessionError, EditorWindowError, WindowHandle, native::GuiTarget};
use std::{cell::Cell, rc::Rc};

#[derive(Clone)]
pub(crate) enum GuiOwner {
    Window(WindowHandle),
    Surface(Rc<Surface>),
}

#[doc(hidden)]
pub struct Surface {
    pub target: GuiTarget,
    pub instance: u64,
    pub active: Cell<bool>,
    pub repaints: Cell<u64>,
    context: EditorContext,
}

impl Surface {
    pub fn new(context: EditorContext, target: GuiTarget) -> Result<Rc<Self>, EditorSessionError> {
        let instance = context
            .transport(crate::native::HostRequest::ClaimToken)?
            .as_u64()
            .ok_or(EditorSessionError::InvalidGuiInstanceToken)?;
        Ok(Rc::new(Self {
            target,
            instance,
            context,
            active: Cell::new(true),
            repaints: Cell::new(0),
        }))
    }
}

impl GuiOwner {
    pub fn check(&self) -> Result<(), EditorGuiError> {
        match self {
            Self::Window(window) => window.check().map_err(|error| match error {
                EditorWindowError::EditorContext(error) => EditorGuiError::EditorContext(error),
                _ => EditorGuiError::WindowRetired,
            }),
            Self::Surface(surface) => {
                surface.context.check_active()?;
                if surface.active.get() {
                    Ok(())
                } else {
                    Err(EditorGuiError::SurfaceRetired)
                }
            }
        }
    }
    pub fn target(&self) -> GuiTarget {
        match self {
            Self::Window(window) => GuiTarget::Window { id: window.id().into() },
            Self::Surface(surface) => surface.target.clone(),
        }
    }
    pub fn instance(&self) -> u64 {
        match self {
            Self::Window(window) => window.instance(),
            Self::Surface(surface) => surface.instance,
        }
    }
    pub fn repaint(&self) -> Result<(), EditorGuiError> {
        self.check()?;
        match self {
            Self::Window(window) => window.repaint().map_err(|error| match error {
                EditorWindowError::EditorContext(error) => EditorGuiError::EditorContext(error),
                EditorWindowError::TooManyRepaintRequests => EditorGuiError::TooManyRepaintRequests,
                _ => EditorGuiError::WindowRetired,
            }),
            Self::Surface(surface) => {
                if matches!(surface.target, GuiTarget::Inspector { .. }) {
                    surface.context.invoke(
                        acacia_editor_protocol::routes::api::EDITOR_WINDOW_APPLICATION_REPAINT_ALL,
                        serde_json::json!({}),
                    )?;
                }
                surface.repaints.set(
                    surface
                        .repaints
                        .get()
                        .checked_add(1)
                        .ok_or(EditorGuiError::TooManyRepaintRequests)?,
                );
                Ok(())
            }
        }
    }
}
