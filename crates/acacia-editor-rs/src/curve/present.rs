use super::{CurveDomain, CurveEditor, CurveSurface, editor::CurveEdit};
use crate::{EditorGui, EditorGuiError, UIPresentation, UIPresentationError};
use acacia_ui_api::{
    UIActionPayloadData, UIElementId, UIEventId, UIEventPhase, UIPointerButton, UIValueData,
    presentation::UIActionEvent,
};
use std::{fmt, rc::Rc};

/// Why presenting a [`CurveEditor`] to its UI document failed.
#[derive(Debug)]
pub enum CurvePresentError {
    UIPresentation(UIPresentationError),
    MissingElement { id: String },
}

impl fmt::Display for CurvePresentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UIPresentation(error) => fmt::Display::fmt(error, f),
            Self::MissingElement { id } => write!(f, "The curve document has no element '{id}'"),
        }
    }
}

impl std::error::Error for CurvePresentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UIPresentation(error) => Some(error),
            Self::MissingElement { .. } => None,
        }
    }
}

impl From<UIPresentationError> for CurvePresentError {
    fn from(error: UIPresentationError) -> Self {
        Self::UIPresentation(error)
    }
}

/// One pooled handle as last written: where it stands, and whether selected.
type Slot = Option<([f32; 2], bool)>;

/// The elements of one mounted document, and what was last written to them.
pub(super) struct Presented {
    points: Vec<UIElementId>,
    inserts: Vec<UIElementId>,
    sent_points: Vec<Slot>,
    sent_inserts: Vec<Slot>,
    line: Option<String>,
    readout: Option<String>,
}

fn pool(ui: &UIPresentation, id: &str, part: &str, count: usize) -> Result<Vec<UIElementId>, CurvePresentError> {
    (0..count)
        .map(|index| {
            let name = format!("{id}-{part}-{index}");
            ui.find_element(&name)?
                .ok_or(CurvePresentError::MissingElement { id: name })
        })
        .collect()
}

impl<D: CurveDomain> CurveEditor<D> {
    /// Bring the document up to date, writing only what changed. A window
    /// calls this once its document can have mounted, as from `on_update`; a
    /// control bound with [`bind_curve`] then keeps itself current. Before the
    /// document mounts there is nothing to write.
    pub fn present(&mut self, ui: &UIPresentation) -> Result<(), CurvePresentError> {
        let Some(document) = ui.document_instance()? else {
            return Ok(());
        };
        let id = self.surface.id.clone();
        if self.mounted != Some(document) || self.presented.is_none() {
            let capacity = self.surface.capacity;
            self.presented = Some(Presented {
                points: pool(ui, &id, "point", capacity)?,
                inserts: pool(ui, &id, "insert", capacity.saturating_sub(1))?,
                sent_points: vec![None; capacity],
                sent_inserts: vec![None; capacity.saturating_sub(1)],
                line: None,
                readout: None,
            });
            self.mounted = Some(document);
            // A fresh document shows every pooled handle until told otherwise.
            let presented = self.presented.as_mut().unwrap();
            for element in presented.points.iter().chain(&presented.inserts) {
                ui.set_visible(*element, false)?;
            }
        }
        let points = self.point_handles();
        let inserts = self.insert_handles();
        let selected = self.selected();
        let line = self.line_path();
        let readout = self.readout();
        let half = self.surface.handle / 2.0;
        let presented = self.presented.as_mut().unwrap();
        if presented.line.as_ref() != Some(&line) {
            ui.set_binding(&format!("{id}-line"), line.as_str())?;
            presented.line = Some(line);
        }
        if presented.readout.as_ref() != Some(&readout) {
            ui.set_binding(&format!("{id}-readout"), readout.as_str())?;
            presented.readout = Some(readout);
        }
        let place = |part: &str, index: usize, element: UIElementId, sent: &mut Slot, wanted: Slot| {
            if *sent == wanted {
                return Ok::<_, UIPresentationError>(());
            }
            match wanted {
                None => {
                    ui.set_visible(element, false)?;
                }
                Some(([x, y], chosen)) => {
                    if sent.is_none() {
                        ui.set_visible(element, true)?;
                    }
                    if sent.is_none_or(|(at, _)| at != [x, y]) {
                        ui.set_binding(&format!("{id}-{part}-{index}-x"), f64::from(x - half))?;
                        ui.set_binding(&format!("{id}-{part}-{index}-y"), f64::from(y - half))?;
                    }
                    if sent.is_none_or(|(_, was)| was != chosen) {
                        ui.set_class(element, "selected", chosen)?;
                    }
                }
            }
            *sent = wanted;
            Ok(())
        };
        for (index, element) in presented.points.iter().enumerate() {
            let wanted = points
                .get(index)
                .copied()
                .flatten()
                .map(|at| (at, selected == Some(index)));
            place("point", index, *element, &mut presented.sent_points[index], wanted)?;
        }
        if let Some(inserts) = inserts {
            for (index, element) in presented.inserts.iter().enumerate() {
                let wanted = inserts.get(index).copied().flatten().map(|at| (at, false));
                place("insert", index, *element, &mut presented.sent_inserts[index], wanted)?;
            }
        }
        Ok(())
    }
}

/// How much one zoom button multiplies the view's zoom by.
const ZOOM_STEP: f64 = 2.0;

/// Answer the document's curve actions: `editor` reaches the window's control,
/// and `commit` writes each finished gesture through the journaled route that
/// owns the curve. A commit that fails puts the curve back as the document
/// still holds it, and reports the failure.
pub fn bind_curve<T, D>(
    gui: &EditorGui<T>,
    surface: &CurveSurface,
    editor: fn(&mut T) -> &mut CurveEditor<D>,
    commit: impl Fn(
        &mut T,
        &EditorGui<T>,
        &CurveEdit<D::Interpolation>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>
    + 'static,
) -> Result<(), EditorGuiError>
where
    T: 'static,
    D: CurveDomain,
{
    let (id, capacity) = (surface.id.as_str(), surface.capacity);
    let commit = Rc::new(commit);
    let surface_id = format!("{id}-surface");
    let finish = move |window: &mut T,
                       gui: &EditorGui<T>,
                       edit: Option<CurveEdit<D::Interpolation>>,
                       focus_surface: bool|
          -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let written = edit.map_or(Ok(()), |edit| {
            commit(window, gui, &edit).inspect_err(|_| {
                let _ = editor(window).set_points(edit.previous.clone());
            })
        });
        if let Some(presentation) = gui.presentation()? {
            if focus_surface && let Some(surface_element) = presentation.find_element(&surface_id)? {
                let _ = presentation.try_focus(surface_element);
            }
            editor(window).present(&presentation)?;
        }
        written
    };
    for index in 0..capacity {
        let finish = finish.clone();
        gui.on_action(&format!("{id}-point-{index}"), move |window, gui, action| {
            let started = action.event.what() == (UIEventId::Press, UIEventPhase::Start);
            match gesture(editor(window), action, |editor, at| editor.press_point(index, at)) {
                Gesture::Unrelated => Ok(()),
                Gesture::Preview => finish(window, gui, None, started),
                Gesture::Finished(edit) => finish(window, gui, edit, false),
            }
        })?;
    }
    for index in 0..capacity.saturating_sub(1) {
        let finish = finish.clone();
        gui.on_action(&format!("{id}-insert-{index}"), move |window, gui, action| {
            let started = action.event.what() == (UIEventId::Press, UIEventPhase::Start);
            match gesture(editor(window), action, |editor, at| editor.press_insert(index, at)) {
                Gesture::Unrelated => Ok(()),
                Gesture::Preview => finish(window, gui, None, started),
                Gesture::Finished(edit) => finish(window, gui, edit, false),
            }
        })?;
    }
    let cancel = finish.clone();
    gui.on_action(&format!("{id}-cancel"), move |window, gui, action| {
        if action.event.what() == (UIEventId::Command, UIEventPhase::End) && editor(window).cancel() {
            cancel(window, gui, None, false)?;
        }
        Ok(())
    })?;
    let delete = finish.clone();
    gui.on_action(&format!("{id}-delete"), move |window, gui, action| {
        if action.event.what() == (UIEventId::Command, UIEventPhase::End)
            && let Some(edit) = editor(window).delete_selected()
        {
            delete(window, gui, Some(edit), false)?;
        }
        Ok(())
    })?;
    for (name, factor) in [("in", ZOOM_STEP), ("out", 1.0 / ZOOM_STEP)] {
        let finish = finish.clone();
        gui.on_action(&format!("{id}-zoom-{name}"), move |window, gui, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                editor(window).zoom(factor)?;
                finish(window, gui, None, false)?;
            }
            Ok(())
        })?;
    }
    gui.on_action(&format!("{id}-surface"), move |window, gui, action| {
        if let Some(key) = key_down(&action) {
            match key {
                "Escape" if editor(window).cancel() => {
                    finish(window, gui, None, false)?;
                }
                "Delete" => {
                    if let Some(edit) = editor(window).delete_selected() {
                        finish(window, gui, Some(edit), false)?;
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        if pan(editor(window), action) {
            finish(window, gui, None, false)?;
        }
        Ok(())
    })
}

fn key_down<'a>(action: &'a UIActionEvent<'a>) -> Option<&'a str> {
    if action.event.what() != (UIEventId::Key, UIEventPhase::Start) {
        return None;
    }
    let Ok(UIActionPayloadData::Value(value)) = action.event.payload.data() else {
        return None;
    };
    let Ok(UIValueData::Text(text)) = value.data() else {
        return None;
    };
    action.message.string(text).ok()
}

enum Gesture<I> {
    Unrelated,
    Preview,
    Finished(Option<CurveEdit<I>>),
}

fn gesture<D: CurveDomain>(
    editor: &mut CurveEditor<D>,
    action: UIActionEvent<'_>,
    press: impl FnOnce(&mut CurveEditor<D>, [f32; 2]) -> bool,
) -> Gesture<D::Interpolation> {
    let what = action.event.what();
    if matches!(
        what,
        (UIEventId::Press, UIEventPhase::Cancel) | (UIEventId::Mount, UIEventPhase::End)
    ) {
        return if editor.cancel() {
            Gesture::Preview
        } else {
            Gesture::Unrelated
        };
    }
    let Ok(UIActionPayloadData::Pointer(pointer)) = action.event.payload.data() else {
        return Gesture::Unrelated;
    };
    let at = [pointer.window_x, pointer.window_y];
    match what {
        (UIEventId::Press, UIEventPhase::Start) if pointer.button == UIPointerButton::Primary => {
            if press(editor, at) {
                Gesture::Preview
            } else {
                Gesture::Unrelated
            }
        }
        (UIEventId::Hover, UIEventPhase::Update) if editor.is_dragging() => {
            if editor.drag_to(at) {
                Gesture::Preview
            } else {
                Gesture::Unrelated
            }
        }
        (UIEventId::Press, UIEventPhase::End) if pointer.button == UIPointerButton::Primary && editor.is_dragging() => {
            editor.drag_to(at);
            Gesture::Finished(editor.release())
        }
        _ => Gesture::Unrelated,
    }
}

/// Follow a press on the surface itself: its travel slides the view.
fn pan<D: CurveDomain>(editor: &mut CurveEditor<D>, action: UIActionEvent<'_>) -> bool {
    match action.event.what() {
        (UIEventId::Press, UIEventPhase::Start) => editor.panning = true,
        (UIEventId::Press, UIEventPhase::End | UIEventPhase::Cancel) | (UIEventId::Mount, UIEventPhase::End) => {
            editor.panning = false;
        }
        (UIEventId::Hover, UIEventPhase::Update) if editor.panning => {
            if let Ok(UIActionPayloadData::Pointer(pointer)) = action.event.payload.data() {
                editor.pan([pointer.delta_x, pointer.delta_y]);
                return true;
            }
        }
        _ => {}
    }
    false
}
