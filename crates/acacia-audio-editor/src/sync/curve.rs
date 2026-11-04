//! An automation on the curve control: what each axis of a parameter and a
//! target means, and the control's actions as a panel receives them.

use acacia_audio::event::CurveShape;
use acacia_audio::{
    AudioEventDefinition, Automation, AutomationTarget, BuiltinParameter, ParameterKind,
};
use acacia_editor_rs::ui::{UiActionPayloadData, UiEventId, UiEventPhase, UiPointerButton};
use acacia_editor_rs::{
    CurveAxis, CurveDomain, CurveEdit, CurveEditor, CurvePoint, CurveSurface, UiAction,
    UiPresentation,
};

/// The document's surface, whose handles and tools take their ids from it.
const CURVE: &str = "sync-curve";
const SURFACE: &str = "sync-curve-surface";
/// The points the document's handle pool can show.
const CAPACITY: usize = 12;
/// How far a built-in without an upper bound shows until a point lies further.
const OPEN_RANGE: f64 = 100.0;
/// How much one zoom button multiplies the view's zoom by.
const ZOOM_STEP: f64 = 2.0;

const SHAPES: [CurveShape; 5] = [
    CurveShape::Linear,
    CurveShape::Log,
    CurveShape::Exponential,
    CurveShape::SCurve,
    CurveShape::Constant,
];

/// What a parameter and a target mean on the control's axes. An automation has
/// one shape, so the control's one interpolation stands for the whole curve.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AutomationDomain {
    x: CurveAxis,
    y: CurveAxis,
}

impl AutomationDomain {
    /// The axes of `automation`, wide enough for every point it holds.
    pub(super) fn of(event: &AudioEventDefinition, automation: &Automation) -> Self {
        let points = automation.points();
        Self {
            x: cover(
                x_axis(event, &automation.parameter),
                points.iter().map(|(x, _)| f64::from(*x)),
            ),
            y: cover(
                y_axis(&automation.target),
                points.iter().map(|(_, y)| f64::from(*y)),
            ),
        }
    }
}

impl CurveDomain for AutomationDomain {
    type Interpolation = CurveShape;

    fn x_axis(&self) -> CurveAxis {
        self.x.clone()
    }

    fn y_axis(&self) -> CurveAxis {
        self.y.clone()
    }

    fn interpolations(&self) -> &[CurveShape] {
        &SHAPES
    }

    /// The runtime's own evaluation, so the line shows what plays.
    fn sample(&self, points: &[CurvePoint<CurveShape>], x: f64) -> f64 {
        let pairs = points.iter().map(|p| (p.x as f32, p.y as f32)).collect();
        match Automation::new("", AutomationTarget::Volume, pairs) {
            Ok(mut curve) => {
                curve.shape = points[0].interpolation;
                f64::from(curve.evaluate(x as f32))
            }
            Err(_) => points.first().map_or(0.0, |point| point.y),
        }
    }

    fn min_points(&self) -> usize {
        1
    }

    fn set_interpolation(
        &self,
        points: &mut [CurvePoint<CurveShape>],
        _selected: usize,
        interpolation: CurveShape,
    ) {
        for point in points {
            point.interpolation = interpolation;
        }
    }
}

/// A rising axis over `low..high`, snapped to a hundredth of its decade. A
/// parameter with one value still needs an axis to draw on.
fn smooth(low: f64, high: f64, unit: &str) -> CurveAxis {
    let high = if high > low { high } else { low + 1.0 };
    let step = 10f64.powf((high - low).log10().floor()) / 100.0;
    CurveAxis::new([low, high], unit).with_snap(step)
}

/// A rising axis over `low..high` that stops at whole values.
fn whole(low: f64, high: f64) -> CurveAxis {
    let high = if high > low { high } else { low + 1.0 };
    CurveAxis::new([low, high], "").with_snap(1.0)
}

/// What a value of the parameter `name` can be. The event's own parameter comes
/// first because it may shadow a built-in, and a labeled one takes its index.
pub(super) fn x_axis(event: &AudioEventDefinition, name: &str) -> CurveAxis {
    if let Some(parameter) = event.parameters.iter().find(|known| known.name == name) {
        return match &parameter.kind {
            ParameterKind::Continuous { min, max, .. } => {
                smooth(f64::from(*min), f64::from(*max), "")
            }
            ParameterKind::Discrete { min, max, .. } => whole(f64::from(*min), f64::from(*max)),
            ParameterKind::Labeled { labels, .. } => {
                whole(0.0, labels.len().saturating_sub(1) as f64)
            }
        };
    }
    let Ok(builtin) = BuiltinParameter::from_name(name) else {
        return smooth(0.0, 1.0, "");
    };
    let (low, high) = builtin.range();
    let high = if high.is_finite() {
        f64::from(high)
    } else {
        OPEN_RANGE
    };
    let unit = match builtin {
        BuiltinParameter::Distance => "m",
        BuiltinParameter::Direction | BuiltinParameter::Elevation => "deg",
        BuiltinParameter::Speed => "m/s",
    };
    smooth(f64::from(low), high, unit)
}

/// What a value on `target` can be. Effect parameters depend on what stands in
/// the slot, which the bus decides, so they show as a unit range until a point
/// lies further.
pub(super) fn y_axis(target: &AutomationTarget) -> CurveAxis {
    match target {
        AutomationTarget::Volume | AutomationTarget::LayerVolume { .. } => smooth(0.0, 2.0, "x"),
        AutomationTarget::PlaybackRate | AutomationTarget::LayerPlaybackRate { .. } => {
            CurveAxis::new([1.0 / 16.0, 4.0], "x").with_snap(1.0 / 16.0)
        }
        AutomationTarget::Transposition => CurveAxis::new([-24.0, 24.0], "st").with_snap(0.5),
        _ => smooth(0.0, 1.0, ""),
    }
}

fn cover(mut axis: CurveAxis, values: impl Iterator<Item = f64>) -> CurveAxis {
    for value in values {
        axis.range = [axis.range[0].min(value), axis.range[1].max(value)];
    }
    axis
}

pub(super) fn surface() -> Result<CurveSurface, String> {
    let property = |name: &str| {
        acacia_ui_style::longhand_id(name).ok_or_else(|| format!("No style property '{name}'"))
    };
    Ok(CurveSurface {
        id: CURVE.to_string(),
        size: [400.0, 200.0],
        capacity: CAPACITY,
        handle: 10.0,
        left: property("left")?,
        top: property("top")?,
    })
}

/// The control's points for `automation`.
pub(super) fn control_points(automation: &Automation) -> Vec<CurvePoint<CurveShape>> {
    automation
        .points()
        .iter()
        .map(|(x, y)| CurvePoint::new(f64::from(*x), f64::from(*y), automation.shape))
        .collect()
}

/// What an action on the control came to.
pub(super) enum CurveOutcome {
    Unrelated,
    /// The view or a gesture in flight changed; only the drawing is behind.
    Redraw,
    /// A finished gesture, for the panel to write.
    Edit(CurveEdit<CurveShape>),
}

/// The control of one mounted panel. A panel has no window to bind the control
/// to, so its actions arrive through the panel's and are dispatched here.
#[derive(Default)]
pub(super) struct AutomationCurve {
    editor: Option<CurveEditor<AutomationDomain>>,
    panning: bool,
}

impl AutomationCurve {
    /// Take up `automation`, keeping the view and the selection while its axes
    /// stand. A curve the control cannot hold stays off it, and the reason is
    /// returned.
    pub(super) fn show(
        &mut self,
        event: &AudioEventDefinition,
        automation: Option<&Automation>,
    ) -> Result<Option<String>, String> {
        let Some(automation) = automation else {
            self.editor = None;
            return Ok(None);
        };
        let domain = AutomationDomain::of(event, automation);
        let points = control_points(automation);
        let taken = match self.editor.take() {
            Some(mut editor) if editor.domain() == &domain => {
                editor.set_points(points).map(|()| editor)
            }
            _ => CurveEditor::new(surface()?, domain, points),
        };
        match taken {
            Ok(editor) => {
                self.editor = Some(editor);
                Ok(None)
            }
            Err(reason) => Ok(Some(reason)),
        }
    }

    /// Put the curve back as the document still holds it.
    pub(super) fn restore(&mut self, points: Vec<CurvePoint<CurveShape>>) -> Result<(), String> {
        match &mut self.editor {
            Some(editor) => editor.set_points(points),
            None => Ok(()),
        }
    }

    pub(super) fn present(&mut self, ui: &UiPresentation) -> Result<(), String> {
        let surface = ui
            .find_element(SURFACE)?
            .ok_or_else(|| format!("The panel document has no element '{SURFACE}'"))?;
        ui.set_visible(surface, self.editor.is_some())?;
        match &mut self.editor {
            Some(editor) => editor.present(ui),
            None => Ok(()),
        }
    }

    /// Answer the action of the element `id`, as the window-bound control would.
    pub(super) fn action(
        &mut self,
        id: &str,
        action: &UiAction<'_>,
    ) -> Result<CurveOutcome, String> {
        let (Some(part), Some(editor)) = (
            id.strip_prefix(CURVE).and_then(|id| id.strip_prefix('-')),
            self.editor.as_mut(),
        ) else {
            return Ok(CurveOutcome::Unrelated);
        };
        let what = action.event.what();
        let outcome = match part {
            "cancel" if what == (UiEventId::Command, UiEventPhase::End) && editor.cancel() => {
                CurveOutcome::Redraw
            }
            "delete" if what == (UiEventId::Command, UiEventPhase::End) => editor
                .delete_selected()
                .map_or(CurveOutcome::Unrelated, CurveOutcome::Edit),
            "zoom-in" | "zoom-out" if what == (UiEventId::Click, UiEventPhase::End) => {
                editor.zoom(if part == "zoom-in" {
                    ZOOM_STEP
                } else {
                    1.0 / ZOOM_STEP
                })?;
                CurveOutcome::Redraw
            }
            "surface" => pan(editor, &mut self.panning, action),
            _ => {
                if let Some(index) = pooled(part, "point-") {
                    gesture(editor, action, |editor, at| editor.press_point(index, at))
                } else if let Some(index) = pooled(part, "insert-") {
                    gesture(editor, action, |editor, at| editor.press_insert(index, at))
                } else {
                    CurveOutcome::Unrelated
                }
            }
        };
        Ok(outcome)
    }
}

fn pooled(part: &str, pool: &str) -> Option<usize> {
    part.strip_prefix(pool)?.parse().ok()
}

fn gesture(
    editor: &mut CurveEditor<AutomationDomain>,
    action: &UiAction<'_>,
    press: impl FnOnce(&mut CurveEditor<AutomationDomain>, [f32; 2]) -> bool,
) -> CurveOutcome {
    let what = action.event.what();
    if matches!(
        what,
        (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
    ) {
        return if editor.cancel() {
            CurveOutcome::Redraw
        } else {
            CurveOutcome::Unrelated
        };
    }
    let Ok(UiActionPayloadData::Pointer(pointer)) = action.event.payload.data() else {
        return CurveOutcome::Unrelated;
    };
    let at = [pointer.window_x, pointer.window_y];
    match what {
        (UiEventId::Press, UiEventPhase::Start)
            if pointer.button == UiPointerButton::Primary && press(editor, at) =>
        {
            CurveOutcome::Redraw
        }
        (UiEventId::Hover, UiEventPhase::Update) if editor.is_dragging() && editor.drag_to(at) => {
            CurveOutcome::Redraw
        }
        (UiEventId::Press, UiEventPhase::End)
            if pointer.button == UiPointerButton::Primary && editor.is_dragging() =>
        {
            editor.drag_to(at);
            editor
                .release()
                .map_or(CurveOutcome::Redraw, CurveOutcome::Edit)
        }
        _ => CurveOutcome::Unrelated,
    }
}

/// Follow a press on the surface itself: its travel slides the view.
fn pan(
    editor: &mut CurveEditor<AutomationDomain>,
    panning: &mut bool,
    action: &UiAction<'_>,
) -> CurveOutcome {
    match action.event.what() {
        (UiEventId::Press, UiEventPhase::Start) => *panning = true,
        (UiEventId::Press, UiEventPhase::End | UiEventPhase::Cancel)
        | (UiEventId::Mount, UiEventPhase::End) => {
            *panning = false;
        }
        (UiEventId::Hover, UiEventPhase::Update) if *panning => {
            if let Ok(UiActionPayloadData::Pointer(pointer)) = action.event.payload.data() {
                editor.pan([pointer.delta_x, pointer.delta_y]);
                return CurveOutcome::Redraw;
            }
        }
        _ => {}
    }
    CurveOutcome::Unrelated
}
