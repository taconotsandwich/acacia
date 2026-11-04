//! What this package's inspector windows have in common: a document of lines that exist in advance,
//! filled from a model that reads through editor routes.

use acacia_editor_rs::{
    EditorGui, EditorWindow, Value,
    ui::{UiEventId, UiEventPhase},
};

pub type InspectorRoutes<'a> = &'a dyn Fn(&str, Value) -> Result<Value, String>;

pub trait InspectorLine {
    fn text(&self) -> &str;
}

/// One kind of line, by `prefix-0` onward. What does not fit says how many more it has.
pub(crate) fn section<T: InspectorLine>(
    lines: &mut Vec<(String, String)>,
    prefix: &str,
    count: usize,
    held: &[T],
) {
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
) -> Result<(), String> {
    // The canvas mounts after the window opens.
    let Ok(presentation) = gui.presentation() else {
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
    act: impl Fn(&mut T) -> Result<(), String> + 'static,
) -> Result<(), String> {
    gui.on_action(&element, move |window, _, action| {
        if action.event.what() == (UiEventId::Click, UiEventPhase::End) {
            act(window)?;
        }
        Ok(())
    })
}
