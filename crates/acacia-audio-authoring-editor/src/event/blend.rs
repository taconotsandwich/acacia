//! The blend panel: where in a parameter's range each layer sounds. A gesture
//! on the curve is one journaled write, as the curve controls ask.

use acacia_audio::{AudioEvent, EventLayer, Instrument};
use acacia_audio_effects::CurveShape;
use acacia_audio_event_model::layer_crossfade::LayerCrossfade;
use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{CurveEdit, CurvePoint};

use crate::curve::{CurveOutcome, parameter_axis};
use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{
    AudioPanel, Diagnostic, DocumentSession, PanelError, PanelHost, action_text,
};

use super::blend_curve::{BlendCurve, crossfade_curve, crossfade_of};
use super::fields::show_part;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;

const LAYER_NAME: &str = "blend-layer-name";
const LAYER_PREVIOUS: &str = "blend-layer-previous";
const LAYER_NEXT: &str = "blend-layer-next";
const PARAMETER: &str = "blend-parameter";
const ADD: &str = "blend-add";
const REMOVE: &str = "blend-remove";
const VALUES: &str = "blend-values";
const NOTE: &str = "blend-note";
const FIELDS: &str = "blend-part-fields";

/// Each shape button, and how the panel names the shape.
const SHAPES: [(&str, CurveShape, &str); 5] = [
    ("blend-shape-linear", CurveShape::Linear, "linear"),
    ("blend-shape-log", CurveShape::Log, "log"),
    ("blend-shape-exponential", CurveShape::Exponential, "exponential"),
    ("blend-shape-s-curve", CurveShape::SCurve, "s-curve"),
    ("blend-shape-constant", CurveShape::Constant, "constant"),
];

acacia_editor_rs::package_asset!("event/blend.html");

audio_panel! {
    id: "acacia-audio.event.blend",
    title: "Blend",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/event/blend.html",
    landmark: LAYER_NAME,
    order: 40,
    actions: &[
        LAYER_PREVIOUS, LAYER_NEXT, PARAMETER, ADD, REMOVE,
        "blend-shape-linear", "blend-shape-log", "blend-shape-exponential",
        "blend-shape-s-curve", "blend-shape-constant",
        "blend-surface", "blend-cancel", "blend-delete", "blend-zoom-in", "blend-zoom-out",
        "blend-point-0", "blend-point-1", "blend-point-2", "blend-point-3",
        "blend-insert-0", "blend-insert-1", "blend-insert-2",
    ],
    make: || Box::new(BlendPanel::default()),
}

fn layer_mut(event: &mut AudioEvent, layer: usize) -> Result<&mut EventLayer, String> {
    match &mut event.instrument {
        Instrument::Layered { layers } => layers
            .get_mut(layer)
            .ok_or_else(|| "This instrument has no such layer.".to_owned()),
        _ => Err("Only a layered instrument blends.".to_owned()),
    }
}

/// Give the layer a crossfade over the whole range of `parameter`, or of the
/// event's first parameter when none is named.
pub(super) fn add_crossfade(event: &mut AudioEvent, layer: usize, parameter: &str) -> Result<(), String> {
    let parameter = match (parameter.trim(), event.parameters.first()) {
        ("", Some(first)) => first.name.clone(),
        ("", None) => return Err("Name the parameter this layer fades over.".to_owned()),
        (named, _) => named.to_owned(),
    };
    let [start, end] = parameter_axis(event, &parameter).range;
    layer_mut(event, layer)?.crossfade = Some(LayerCrossfade {
        parameter,
        start: start as f32,
        end: end as f32,
        fade_in: 0.0,
        fade_out: 0.0,
        shape: CurveShape::Linear,
    });
    Ok(())
}

pub(super) fn remove_crossfade(event: &mut AudioEvent, layer: usize) -> Result<(), String> {
    layer_mut(event, layer)?.crossfade = None;
    Ok(())
}

/// Write what the curve's `points` draw as the layer's crossfade.
pub(super) fn write_points(
    event: &mut AudioEvent,
    layer: usize,
    points: &[CurvePoint<CurveShape>],
) -> Result<(), String> {
    let crossfade = layer_mut(event, layer)?
        .crossfade
        .as_mut()
        .ok_or("This layer has no crossfade.")?;
    *crossfade = crossfade_of(&crossfade.parameter, points)?;
    Ok(())
}

/// How the panel names a layer.
fn layer_text(index: usize, count: usize, layer: &EventLayer) -> String {
    let source = match &layer.event {
        Some(event) => format!("event {event}"),
        None => layer.clip.clone(),
    };
    format!("Layer {} of {count}: {source}", index + 1)
}

fn values_text(crossfade: &LayerCrossfade) -> String {
    let shape = SHAPES
        .iter()
        .find(|(_, shape, _)| *shape == crossfade.shape)
        .map_or("", |(_, _, name)| *name);
    format!(
        "From {} to {}, fading in over {} and out over {}, {shape}",
        crossfade.start, crossfade.end, crossfade.fade_in, crossfade.fade_out
    )
}

/// Write `change` as one journaled step, or leave the document as it was and
/// say why.
fn write_event(
    document: &mut DocumentSession,
    label: &str,
    change: impl FnOnce(&mut AudioEvent) -> Result<(), String>,
) -> Result<bool, PanelError> {
    let mut event: AudioEvent = document.read()?;
    if let Err(reason) = change(&mut event) {
        document.report(Diagnostic::error(Some("crossfade"), reason));
        return Ok(false);
    }
    Ok(document.write(label, event)?)
}

#[derive(Default)]
struct BlendPanel {
    layer: usize,
    /// What the parameter field holds, for a layer yet to have a crossfade.
    parameter: String,
    curve: BlendCurve,
}

impl BlendPanel {
    fn show(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let event: AudioEvent = host.document.read()?;
        let Instrument::Layered { layers } = &event.instrument else {
            show_part(host, FIELDS, false)?;
            host.set_text(NOTE, "Only a layered instrument blends.")?;
            self.curve.show(None).map_err(PanelError::Ui)?;
            return self.curve.present(host.presentation).map_err(PanelError::Ui);
        };
        show_part(host, FIELDS, true)?;
        self.layer = self.layer.min(layers.len().saturating_sub(1));
        let Some(layer) = layers.get(self.layer) else {
            host.set_text(NOTE, "This instrument has no layers yet.")?;
            host.set_text(LAYER_NAME, "")?;
            self.curve.show(None).map_err(PanelError::Ui)?;
            return self.curve.present(host.presentation).map_err(PanelError::Ui);
        };
        host.set_text(LAYER_NAME, &layer_text(self.layer, layers.len(), layer))?;
        if let Some(crossfade) = &layer.crossfade {
            self.parameter.clone_from(&crossfade.parameter);
        }
        host.set_text(PARAMETER, &self.parameter)?;
        self.show_curve(host, &event)
    }

    /// Everything but the fields, which may be being typed into.
    fn show_curve(&mut self, host: &PanelHost<'_>, event: &AudioEvent) -> Result<(), PanelError> {
        let crossfade = match &event.instrument {
            Instrument::Layered { layers } => layers.get(self.layer).and_then(|layer| layer.crossfade.as_ref()),
            _ => None,
        };
        let refused = self
            .curve
            .show(crossfade.map(|crossfade| crossfade_curve(event, crossfade)))
            .map_err(PanelError::Ui)?;
        let note = match (&refused, crossfade) {
            (Some(reason), _) => reason.as_str(),
            (None, None) => "This layer plays at full level whatever the parameter.",
            (None, Some(_)) => "",
        };
        host.set_text(NOTE, note)?;
        host.set_text(VALUES, &crossfade.map_or_else(String::new, values_text))?;
        self.curve.present(host.presentation).map_err(PanelError::Ui)
    }

    fn type_parameter(&mut self, host: &mut PanelHost<'_>, text: &str) -> Result<(), PanelError> {
        text.trim().clone_into(&mut self.parameter);
        let mut event: AudioEvent = host.document.read()?;
        let Ok(layer) = layer_mut(&mut event, self.layer) else {
            return Ok(());
        };
        let Some(crossfade) = &mut layer.crossfade else {
            return Ok(());
        };
        crossfade.parameter.clone_from(&self.parameter);
        let stored = event.clone();
        host.document.stage(|document: &mut AudioEvent| *document = stored)?;
        self.show_curve(host, &event)
    }

    fn commit(&mut self, host: &mut PanelHost<'_>, edit: CurveEdit<CurveShape>) -> Result<(), PanelError> {
        let layer = self.layer;
        host.document.clear_diagnostics();
        let written = write_event(host.document, edit.kind.label(), |event| {
            write_points(event, layer, &edit.points)
        })?;
        if written {
            return self.show(host);
        }
        self.curve.restore(edit.previous).map_err(PanelError::Ui)?;
        self.curve.present(host.presentation).map_err(PanelError::Ui)
    }

    fn click(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        let layer = self.layer;
        match id {
            LAYER_PREVIOUS => self.layer = self.layer.saturating_sub(1),
            LAYER_NEXT => self.layer += 1,
            ADD => {
                let parameter = self.parameter.clone();
                write_event(host.document, "Add Crossfade", |event| {
                    add_crossfade(event, layer, &parameter)
                })?;
            }
            REMOVE => {
                write_event(host.document, "Remove Crossfade", |event| {
                    remove_crossfade(event, layer)
                })?;
            }
            _ => {
                let Some((_, shape, _)) = SHAPES.iter().find(|(button, ..)| *button == id) else {
                    return Ok(());
                };
                return match self.curve.set_shape(*shape).map_err(PanelError::Ui)? {
                    Some(edit) => self.commit(host, edit),
                    None => self.curve.present(host.presentation).map_err(PanelError::Ui),
                };
            }
        }
        self.show(host)
    }
}

impl AudioPanel for BlendPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        self.show(host)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let id = action.authored_id().map_err(PanelError::Ui)?;
        if let Some(text) = action_text(&action)? {
            return self.type_parameter(host, &text);
        }
        match self.curve.action(id, &action).map_err(PanelError::Ui)? {
            CurveOutcome::Redraw => return self.curve.present(host.presentation).map_err(PanelError::Ui),
            CurveOutcome::Edit(edit) => return self.commit(host, edit),
            CurveOutcome::Unrelated => {}
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        let known =
            matches!(id, LAYER_PREVIOUS | LAYER_NEXT | ADD | REMOVE) || SHAPES.iter().any(|(button, ..)| *button == id);
        if !known {
            return Ok(());
        }
        host.document.clear_diagnostics();
        self.click(host, id)
    }
}
