//! One layer's crossfade on the curve control: the parameter across, the level
//! up. The points are the crossfade's own values, so a drag writes what the
//! runtime reads, and the line is the gain it plays.

use acacia_audio::event::{CurveShape, LayerCrossfade};
use acacia_audio::{AudioEventDefinition, BuiltinParameter, ParameterKind};
use acacia_editor_rs::ui::{UiActionPayloadData, UiEventId, UiEventPhase, UiPointerButton};
use acacia_editor_rs::{
    CurveAxis, CurveDomain, CurveEdit, CurveEditor, CurvePoint, CurveSurface, UiAction,
    UiPresentation,
};

/// The document's surface, whose handles and tools take their ids from it.
const CURVE: &str = "blend";
const SURFACE: &str = "blend-surface";
/// A crossfade has four corners at most, which is every handle it needs.
const CAPACITY: usize = 4;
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

/// What a crossfade means on the control's axes. A crossfade has one shape, so
/// the control's one interpolation stands for the whole curve.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BlendDomain {
    x: CurveAxis,
}

impl BlendDomain {
    /// The axes of `crossfade`, wide enough for what it holds.
    pub(super) fn of(event: &AudioEventDefinition, crossfade: &LayerCrossfade) -> Self {
        let mut x = parameter_axis(event, &crossfade.parameter);
        x.range = [
            x.range[0].min(f64::from(crossfade.start)),
            x.range[1].max(f64::from(crossfade.end)),
        ];
        Self { x }
    }
}

impl CurveDomain for BlendDomain {
    type Interpolation = CurveShape;

    fn x_axis(&self) -> CurveAxis {
        self.x.clone()
    }

    /// A corner is either silent or at full level; the shape does the rest.
    fn y_axis(&self) -> CurveAxis {
        CurveAxis::new([0.0, 1.0], "").with_snap(1.0)
    }

    fn interpolations(&self) -> &[CurveShape] {
        &SHAPES
    }

    fn sample(&self, points: &[CurvePoint<CurveShape>], x: f64) -> f64 {
        crossfade_of("", points).map_or(0.0, |crossfade| f64::from(gain(&crossfade, x as f32)))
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

/// The layer's gain at `value`, as the runtime's private `LayerCrossfade::gain`
/// plays it, over the same public shape. A test holds the two together.
pub(super) fn gain(crossfade: &LayerCrossfade, value: f32) -> f32 {
    if !(crossfade.start..=crossfade.end).contains(&value) {
        return 0.0;
    }
    let rise = if crossfade.fade_in > 0.0 {
        (value - crossfade.start) / crossfade.fade_in
    } else {
        1.0
    };
    let fall = if crossfade.fade_out > 0.0 {
        (crossfade.end - value) / crossfade.fade_out
    } else {
        1.0
    };
    crossfade.shape.sample(f64::from(rise.min(fall))) as f32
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
pub(super) fn parameter_axis(event: &AudioEventDefinition, name: &str) -> CurveAxis {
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

/// The corners of `crossfade`. A fade of zero has no corner of its own, nor has
/// a top with no length, so what shows is only what the crossfade holds.
pub(super) fn points_of(crossfade: &LayerCrossfade) -> Vec<CurvePoint<CurveShape>> {
    let start = f64::from(crossfade.start);
    let end = f64::from(crossfade.end);
    let rise = start + f64::from(crossfade.fade_in);
    let fall = end - f64::from(crossfade.fade_out);
    let corner = |x, y| CurvePoint::new(x, y, crossfade.shape);
    let mut points = Vec::with_capacity(CAPACITY);
    if crossfade.fade_in > 0.0 {
        points.push(corner(start, 0.0));
    }
    points.push(corner(rise, 1.0));
    if fall > rise {
        points.push(corner(fall, 1.0));
    }
    if crossfade.fade_out > 0.0 {
        points.push(corner(end, 0.0));
    }
    points
}

/// The crossfade `points` draw, in the runtime's values. The range is where the
/// points begin and end, and the fades run to the first and last at full level.
pub(super) fn crossfade_of(
    parameter: &str,
    points: &[CurvePoint<CurveShape>],
) -> Result<LayerCrossfade, String> {
    const SILENT: &str = "A layer with no point at full level never sounds; keep one at the top.";
    let at_top = |point: &&CurvePoint<CurveShape>| point.y >= 0.5;
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return Err(SILENT.to_owned());
    };
    let (Some(rise), Some(fall)) = (points.iter().find(at_top), points.iter().rev().find(at_top))
    else {
        return Err(SILENT.to_owned());
    };
    let start = first.x as f32;
    let end = last.x as f32;
    let room = f64::from(end) - f64::from(start);
    let fade_in = (rise.x - f64::from(start)) as f32;
    let mut fade_out = (f64::from(end) - fall.x) as f32;
    // Rounding to the runtime's precision must not carry the fades past the range.
    if f64::from(fade_in) + f64::from(fade_out) > room {
        fade_out = ((room - f64::from(fade_in)) * (1.0 - f64::from(f32::EPSILON))).max(0.0) as f32;
    }
    Ok(LayerCrossfade {
        parameter: parameter.to_owned(),
        start,
        end,
        fade_in,
        fade_out,
        shape: first.interpolation,
    })
}

pub(super) fn surface() -> Result<CurveSurface, String> {
    let property = |name: &str| {
        acacia_ui_style::longhand_id(name).ok_or_else(|| format!("No style property '{name}'"))
    };
    Ok(CurveSurface {
        id: CURVE.to_string(),
        size: [400.0, 160.0],
        capacity: CAPACITY,
        handle: 10.0,
        left: property("left")?,
        top: property("top")?,
    })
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
pub(super) struct BlendCurve {
    editor: Option<CurveEditor<BlendDomain>>,
    panning: bool,
}

impl BlendCurve {
    /// Take up `crossfade`, keeping the view and the selection while its axes
    /// stand. A crossfade the control cannot hold stays off it, and the reason
    /// is returned.
    pub(super) fn show(
        &mut self,
        event: &AudioEventDefinition,
        crossfade: Option<&LayerCrossfade>,
    ) -> Result<Option<String>, String> {
        let Some(crossfade) = crossfade else {
            self.editor = None;
            return Ok(None);
        };
        let domain = BlendDomain::of(event, crossfade);
        let points = points_of(crossfade);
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

    /// Change the whole curve's shape, which the control asks a selection for.
    pub(super) fn set_shape(
        &mut self,
        shape: CurveShape,
    ) -> Result<Option<CurveEdit<CurveShape>>, String> {
        let Some(editor) = &mut self.editor else {
            return Ok(None);
        };
        if editor.selected().is_none() {
            editor.select(Some(0))?;
        }
        editor.set_interpolation(shape)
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
    editor: &mut CurveEditor<BlendDomain>,
    action: &UiAction<'_>,
    press: impl FnOnce(&mut CurveEditor<BlendDomain>, [f32; 2]) -> bool,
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
        (UiEventId::Press, UiEventPhase::Start) if pointer.button == UiPointerButton::Primary => {
            if press(editor, at) {
                CurveOutcome::Redraw
            } else {
                CurveOutcome::Unrelated
            }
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
    editor: &mut CurveEditor<BlendDomain>,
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
