//! The curve control of a mounted panel, for curves shaped the runtime's way. A
//! panel has no window to bind the control to, so its actions arrive through the
//! panel's and are dispatched here.

use acacia_audio::{AudioEvent, BuiltinParameter, ParameterKind};
use acacia_audio_effects::CurveShape;
use acacia_editor_rs::ui::{
    UICommandId, UICommandTarget, UIEvent, UIMessageRootKind, UIMessageWriter, UIPointerButton, UIPresentationCommand,
    UIPresentationCommandData, UIPresentationCommands,
};
use acacia_editor_rs::{
    CurveAxis, CurveDomain, CurveEdit, CurveEditor, CurveEditorError, CurvePoint, CurvePresentError, CurveSurface,
    UIPresentation,
};

/// How far a built-in without an upper bound shows until a point lies further.
const OPEN_RANGE: f64 = 100.0;
/// How much one zoom button multiplies the view's zoom by.
const ZOOM_STEP: f64 = 2.0;
/// The side of a curve handle, in pixels; drives both `CurveSurface::handle`
/// and the surface's CSS custom property bindings so layout and hit-testing
/// share one source of truth.
const HANDLE_SIZE: f32 = 10.0;

pub(crate) const CURVE_SHAPES: [CurveShape; 5] = [
    CurveShape::Linear,
    CurveShape::Log,
    CurveShape::Exponential,
    CurveShape::SCurve,
    CurveShape::Constant,
];

/// A rising axis over `low..high`, snapped to a hundredth of its decade. A
/// parameter with one value still needs an axis to draw on.
pub(crate) fn smooth_axis(low: f64, high: f64, unit: &str) -> CurveAxis {
    let high = if high > low { high } else { low + 1.0 };
    let step = 10f64.powf((high - low).log10().floor()) / 100.0;
    CurveAxis::new([low, high], unit).with_snap(step)
}

/// A rising axis over `low..high` that stops at whole values.
fn whole_axis(low: f64, high: f64) -> CurveAxis {
    let high = if high > low { high } else { low + 1.0 };
    CurveAxis::new([low, high], "").with_snap(1.0)
}

/// What a value of the parameter `name` can be. The event's own parameter comes
/// first because it may shadow a built-in, and a labeled one takes its index.
pub(crate) fn parameter_axis(event: &AudioEvent, name: &str) -> CurveAxis {
    if let Some(parameter) = event.parameters.iter().find(|known| known.name == name) {
        return match &parameter.kind {
            ParameterKind::Continuous { min, max, .. } => smooth_axis(f64::from(*min), f64::from(*max), ""),
            ParameterKind::Discrete { min, max, .. } => whole_axis(f64::from(*min), f64::from(*max)),
            ParameterKind::Labeled { labels, .. } => whole_axis(0.0, labels.len().saturating_sub(1) as f64),
        };
    }
    let Ok(builtin) = BuiltinParameter::from_name(name) else {
        return smooth_axis(0.0, 1.0, "");
    };
    let (low, high) = builtin.range();
    let high = if high.is_finite() { f64::from(high) } else { OPEN_RANGE };
    let unit = match builtin {
        BuiltinParameter::Distance => "m",
        BuiltinParameter::Direction | BuiltinParameter::Elevation => "deg",
        BuiltinParameter::Speed => "m/s",
    };
    smooth_axis(f64::from(low), high, unit)
}

/// A curve's place in its panel's document, whose handles and tools take their
/// ids from `ID`.
pub(crate) trait PanelCurveDomain: CurveDomain<Interpolation = CurveShape> + PartialEq {
    const ID: &'static str;
    /// The surface's authored size, in pixels.
    const SIZE: [f32; 2];
    /// The points the document's handle pool can show.
    const CAPACITY: usize;
}

pub(crate) fn curve_surface<D: PanelCurveDomain>() -> CurveSurface {
    CurveSurface {
        id: D::ID.to_string(),
        size: D::SIZE,
        capacity: D::CAPACITY,
        handle: HANDLE_SIZE,
    }
}

/// What an action on the control came to.
pub(crate) enum CurveOutcome {
    Unrelated,
    /// The view or a gesture in flight changed; only the drawing is behind.
    Redraw,
    /// A finished gesture, for the panel to write.
    Edit(CurveEdit<CurveShape>),
}

/// The control of one mounted panel.
pub(crate) struct PanelCurve<D: PanelCurveDomain> {
    editor: Option<CurveEditor<D>>,
    panning: bool,
    focus_surface: bool,
}

impl<D: PanelCurveDomain> Default for PanelCurve<D> {
    fn default() -> Self {
        Self {
            editor: None,
            panning: false,
            focus_surface: false,
        }
    }
}

impl<D: PanelCurveDomain> PanelCurve<D> {
    /// Take up a curve, keeping the view and the selection while its axes stand.
    /// A curve the control cannot hold stays off it, and the reason is returned.
    pub(crate) fn show(&mut self, curve: Option<(D, Vec<CurvePoint<CurveShape>>)>) -> Option<String> {
        let Some((domain, points)) = curve else {
            self.editor = None;
            return None;
        };
        let taken = match self.editor.take() {
            Some(mut editor) if editor.domain() == &domain => editor.set_points(points).map(|()| editor),
            _ => CurveEditor::new(curve_surface::<D>(), domain, points),
        };
        match taken {
            Ok(editor) => {
                self.editor = Some(editor);
                None
            }
            Err(reason) => Some(reason.to_string()),
        }
    }

    /// Put the curve back as the document still holds it.
    pub(crate) fn restore(&mut self, points: Vec<CurvePoint<CurveShape>>) -> Result<(), CurveEditorError> {
        match &mut self.editor {
            Some(editor) => editor.set_points(points),
            None => Ok(()),
        }
    }

    /// Change the whole curve's shape, which the control asks a selection for.
    pub(crate) fn set_shape(&mut self, shape: CurveShape) -> Result<Option<CurveEdit<CurveShape>>, CurveEditorError> {
        let Some(editor) = &mut self.editor else {
            return Ok(None);
        };
        if editor.selected().is_none() {
            editor.select(Some(0))?;
        }
        editor.set_interpolation(shape)
    }

    pub(crate) fn present(&mut self, ui: &UIPresentation) -> Result<(), CurvePresentError> {
        let id = format!("{}-surface", D::ID);
        let surface = ui.find_element(&id)?.ok_or(CurvePresentError::MissingElement { id })?;
        ui.set_hidden(surface, self.editor.is_none())?;
        if std::mem::take(&mut self.focus_surface) && self.editor.is_some() {
            let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
            let element = if surface.index() == u32::MAX && surface.generation() == 0 {
                0
            } else {
                (u64::from(surface.generation()) << 32) | u64::from(surface.index())
            };
            let command = UIPresentationCommand::new(UIPresentationCommandData::TryFocus(UICommandTarget {
                command: UICommandId::new(1),
                element,
            }));
            let commands = writer.push_list(&[command]).expect("single focus command fits");
            let bytes = writer
                .finish(&UIPresentationCommands {
                    producing_frame: 0,
                    commands,
                })
                .expect("single focus command encodes");
            let _ = ui.execute(&bytes);
        }
        if let Some(editor) = &mut self.editor {
            ui.set_binding(&format!("{}-handle", D::ID), f64::from(HANDLE_SIZE))?;
            ui.set_binding(&format!("{}-plot-w", D::ID), f64::from(D::SIZE[0]))?;
            ui.set_binding(&format!("{}-plot-h", D::ID), f64::from(D::SIZE[1]))?;
            editor.present(ui)?;
        }
        Ok(())
    }

    /// Answer the action of the element `id`, as the window-bound control would.
    pub(crate) fn action(&mut self, id: &str, event: &UIEvent) -> Result<CurveOutcome, CurveEditorError> {
        let (Some(part), Some(editor)) = (
            id.strip_prefix(D::ID).and_then(|id| id.strip_prefix('-')),
            self.editor.as_mut(),
        ) else {
            return Ok(CurveOutcome::Unrelated);
        };
        let kind = event.event_type();
        let outcome = match part {
            "cancel" if kind == "command" && editor.cancel() => CurveOutcome::Redraw,
            "delete" if kind == "command" => editor
                .delete_selected()
                .map_or(CurveOutcome::Unrelated, CurveOutcome::Edit),
            "zoom-in" | "zoom-out" if kind == "click" => {
                editor.zoom(if part == "zoom-in" { ZOOM_STEP } else { 1.0 / ZOOM_STEP })?;
                CurveOutcome::Redraw
            }
            "surface" => {
                if let Some(key) = key_down(event) {
                    match key {
                        "Escape" if editor.cancel() => CurveOutcome::Redraw,
                        "Delete" => editor
                            .delete_selected()
                            .map_or(CurveOutcome::Unrelated, CurveOutcome::Edit),
                        _ => CurveOutcome::Unrelated,
                    }
                } else {
                    pan(editor, &mut self.panning, event)
                }
            }
            _ => {
                let started = kind == "pointerdown";
                let out = if let Some(index) = pooled(part, "point-") {
                    gesture(editor, event, |editor, at| editor.press_point(index, at))
                } else if let Some(index) = pooled(part, "insert-") {
                    gesture(editor, event, |editor, at| editor.press_insert(index, at))
                } else {
                    CurveOutcome::Unrelated
                };
                if started && matches!(out, CurveOutcome::Redraw) {
                    self.focus_surface = true;
                }
                out
            }
        };
        Ok(outcome)
    }
}

fn pooled(part: &str, pool: &str) -> Option<usize> {
    part.strip_prefix(pool)?.parse().ok()
}

fn key_down(event: &UIEvent) -> Option<&str> {
    if event.event_type() != "keydown" {
        return None;
    }
    event.as_keyboard().map(|keyboard| keyboard.key.as_str())
}

fn gesture<D: PanelCurveDomain>(
    editor: &mut CurveEditor<D>,
    event: &UIEvent,
    press: impl FnOnce(&mut CurveEditor<D>, [f32; 2]) -> bool,
) -> CurveOutcome {
    let kind = event.event_type();
    if kind == "pointercancel" {
        return if editor.cancel() {
            CurveOutcome::Redraw
        } else {
            CurveOutcome::Unrelated
        };
    }
    let Some(pointer) = event.as_pointer() else {
        return CurveOutcome::Unrelated;
    };
    let at = [pointer.client_x, pointer.client_y];
    match kind {
        "pointerdown" if pointer.button == UIPointerButton::Primary && press(editor, at) => CurveOutcome::Redraw,
        "pointermove" if editor.is_dragging() && editor.drag_to(at) => CurveOutcome::Redraw,
        "pointerup" if pointer.button == UIPointerButton::Primary && editor.is_dragging() => {
            editor.drag_to(at);
            editor.release().map_or(CurveOutcome::Redraw, CurveOutcome::Edit)
        }
        _ => CurveOutcome::Unrelated,
    }
}

/// Follow a press on the surface itself: its travel slides the view.
fn pan<D: PanelCurveDomain>(editor: &mut CurveEditor<D>, panning: &mut bool, event: &UIEvent) -> CurveOutcome {
    match event.event_type() {
        "pointerdown" => *panning = true,
        "pointerup" | "pointercancel" => {
            *panning = false;
        }
        "pointermove" if *panning => {
            if let Some(pointer) = event.as_pointer() {
                editor.pan([pointer.movement_x, pointer.movement_y]);
                return CurveOutcome::Redraw;
            }
        }
        _ => {}
    }
    CurveOutcome::Unrelated
}
