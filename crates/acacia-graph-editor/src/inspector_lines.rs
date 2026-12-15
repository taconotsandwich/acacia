//! What this package's inspector windows have in common: a document of lines that exist in advance,
//! filled from a model that reads through editor routes.

use std::time::Duration;

use acacia_editor_rs::{
    EditorContext, EditorContextError, EditorGui, EditorGuiError, EditorWindow, Value, WindowHandle,
    ui::{UiEventId, UiEventPhase},
};

/// Failure invoking an editor route from an inspector model.
#[derive(Debug)]
pub enum InspectorRouteError {
    EditorContext(EditorContextError),
    ReplyMessage(String),
    EncodeResponse(serde_json::Error),
}

impl std::fmt::Display for InspectorRouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EditorContext(source) => write!(f, "{source}"),
            Self::ReplyMessage(message) => write!(f, "{message}"),
            Self::EncodeResponse(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for InspectorRouteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(source) => Some(source),
            Self::EncodeResponse(source) => Some(source),
            Self::ReplyMessage(_) => None,
        }
    }
}

pub type InspectorRoutes<'a> = &'a dyn Fn(&str, Value) -> Result<Value, InspectorRouteError>;

pub trait InspectorLine {
    fn text(&self) -> &str;
}

/// One kind of line, by `prefix-0` onward. What does not fit says how many more it has.
pub(crate) fn section<T: InspectorLine>(lines: &mut Vec<(String, String)>, prefix: &str, count: usize, held: &[T]) {
    for index in 0..count {
        let text = held.get(index).map_or("", InspectorLine::text);
        lines.push((format!("{prefix}-{index}"), text.to_owned()));
    }
    if held.len() > count {
        let last = lines.last_mut().expect("the document holds lines");
        last.1 = format!("and {} more", held.len() - count + 1);
    }
}

/// Draw `lines`, unless they are what `painted` says is already on screen.
pub(crate) fn paint<T: EditorWindow>(
    gui: &EditorGui<T>,
    lines: Vec<(String, String)>,
    painted: &mut Vec<(String, String)>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // The canvas mounts after the window opens.
    let Some(presentation) = gui.presentation()? else {
        return Ok(());
    };
    if lines == *painted {
        return Ok(());
    }
    for (element, text) in &lines {
        if let Some(element) = presentation.find_element(element)? {
            presentation.set_text(element, text)?;
        }
    }
    gui.request_repaint()?;
    *painted = lines;
    Ok(())
}

pub(crate) fn on_click<T: EditorWindow>(
    gui: &EditorGui<T>,
    element: String,
    act: impl Fn(&mut T) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + 'static,
) -> Result<(), EditorGuiError> {
    gui.on_action(&element, move |window, _, action| {
        if action.event.what() == (UiEventId::Click, UiEventPhase::End) {
            act(window)?;
        }
        Ok(())
    })
}

pub(crate) trait InspectorModel {
    fn report_error(&mut self, error: String);
}

pub(crate) struct InspectorWindowCore<W: EditorWindow, M> {
    pub(crate) inspection: M,
    gui: Option<EditorGui<W>>,
    /// The text every element shows, so an unchanged answer draws nothing.
    painted: Vec<(String, String)>,
}

impl<W: EditorWindow, M: Default> Default for InspectorWindowCore<W, M> {
    fn default() -> Self {
        Self {
            inspection: M::default(),
            gui: None,
            painted: Vec::new(),
        }
    }
}

impl<W: EditorWindow, M: InspectorModel> InspectorWindowCore<W, M> {
    #[cfg(test)]
    pub(crate) fn new(inspection: M) -> Self {
        Self {
            inspection,
            gui: None,
            painted: Vec::new(),
        }
    }

    pub(crate) fn on_enable(
        window: &WindowHandle,
        interval: Duration,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window.properties_mut()?.set_update_interval(interval)?;
        Ok(())
    }

    pub(crate) fn set_gui(&mut self, gui: &EditorGui<W>) {
        self.gui = Some(gui.clone());
        self.painted.clear();
    }

    pub(crate) fn with_routes<E: std::fmt::Display>(
        &mut self,
        act: impl FnOnce(&mut M, InspectorRoutes<'_>) -> Result<(), E>,
        render_lines: impl FnOnce(&M) -> Vec<(String, String)>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let context = EditorContext::current()?;
        let routes = |route: &str, arguments: Value| {
            context
                .invoke(route, arguments)
                .map_err(InspectorRouteError::EditorContext)
        };
        if let Err(error) = act(&mut self.inspection, &routes) {
            self.inspection.report_error(error.to_string());
        }
        match &self.gui {
            Some(gui) => {
                paint(gui, render_lines(&self.inspection), &mut self.painted)?;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

pub(crate) fn header_lines(status: &str, notice: &str) -> Vec<(String, String)> {
    vec![
        ("status".to_owned(), status.to_owned()),
        ("notice".to_owned(), notice.to_owned()),
    ]
}
