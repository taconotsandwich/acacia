//! The automation panel: curves from a parameter to what it drives, shaped on
//! the curve control or typed as points.

use acacia_audio::dsp::chain::MAX_EFFECTS;
use acacia_audio::event::CurveShape;
use acacia_audio::{AudioEventDefinition, Automation, AutomationTarget, ParameterKind};
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{CurveEdit, CurveEditKind, UiAction};

use crate::document::{
    AudioPanel, CurveOutcome, Diagnostic, PanelHost, action_text, audio_panel,
    bus_reference_diagnostics, document_check, parameter_axis, parse_document,
};
use crate::event::EVENT_DATA_TYPE;
use crate::mixer::MASTER_BUS;

use super::curve::{AutomationCurve, automation_curve};
use super::write_event;

const LIST: &str = "sync-automation-list";
const ROW: &str = "sync-automation-row";
const PARAMETER: &str = "sync-automation-parameter";
const TARGET: &str = "sync-automation-target";
const POINTS: &str = "sync-automation-points";
const NOTE: &str = "sync-automation-note";
const ADD: &str = "sync-automation-add";
const SET: &str = "sync-automation-set";
const REMOVE: &str = "sync-automation-remove";

/// Each shape button, and how the list names the shape.
const SHAPES: [(&str, CurveShape, &str); 5] = [
    ("sync-automation-linear", CurveShape::Linear, "linear"),
    ("sync-automation-log", CurveShape::Log, "log"),
    (
        "sync-automation-exponential",
        CurveShape::Exponential,
        "exponential",
    ),
    ("sync-automation-s-curve", CurveShape::SCurve, "s-curve"),
    ("sync-automation-constant", CurveShape::Constant, "constant"),
];

const ACTIONS: &[&str] = &[
    ROW,
    PARAMETER,
    TARGET,
    POINTS,
    ADD,
    SET,
    REMOVE,
    SHAPES[0].0,
    SHAPES[1].0,
    SHAPES[2].0,
    SHAPES[3].0,
    SHAPES[4].0,
    "sync-curve-surface",
    "sync-curve-cancel",
    "sync-curve-delete",
    "sync-curve-zoom-in",
    "sync-curve-zoom-out",
    "sync-curve-point-0",
    "sync-curve-point-1",
    "sync-curve-point-2",
    "sync-curve-point-3",
    "sync-curve-point-4",
    "sync-curve-point-5",
    "sync-curve-point-6",
    "sync-curve-point-7",
    "sync-curve-point-8",
    "sync-curve-point-9",
    "sync-curve-point-10",
    "sync-curve-point-11",
    "sync-curve-insert-0",
    "sync-curve-insert-1",
    "sync-curve-insert-2",
    "sync-curve-insert-3",
    "sync-curve-insert-4",
    "sync-curve-insert-5",
    "sync-curve-insert-6",
    "sync-curve-insert-7",
    "sync-curve-insert-8",
    "sync-curve-insert-9",
    "sync-curve-insert-10",
];

acacia_editor_rs::package_asset!("sync/automation.html");

audio_panel! {
    id: "acacia-audio.sync.automation",
    title: "Automation",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/sync/automation.html",
    landmark: LIST,
    order: 110,
    actions: ACTIONS,
    make: || Box::<AutomationPanel>::default(),
}

document_check!(EVENT_DATA_TYPE, check_automation);

/// A target as the panel's field spells it.
pub(super) fn target_text(target: &AutomationTarget) -> String {
    match target {
        AutomationTarget::Volume => "volume".into(),
        AutomationTarget::PlaybackRate => "playback_rate".into(),
        AutomationTarget::Transposition => "transposition".into(),
        AutomationTarget::EffectParam { slot, index } => format!("effect_param {slot} {index}"),
        AutomationTarget::SendLevel { target_bus } => format!("send_level {target_bus}"),
        AutomationTarget::LayerVolume { layer } => format!("layer_volume {layer}"),
        AutomationTarget::LayerPlaybackRate { layer } => format!("layer_playback_rate {layer}"),
        AutomationTarget::BusVolume { bus } => format!("bus_volume {bus}"),
        AutomationTarget::BusSendLevel { bus, target_bus } => {
            format!("bus_send_level {bus} {target_bus}")
        }
        AutomationTarget::BusEffectParam { bus, slot, index } => {
            format!("bus_effect_param {bus} {slot} {index}")
        }
    }
}

/// The target the panel's field spells. A bus target is shared by every instance
/// of an event, so it never comes from here.
pub(super) fn parse_target(text: &str) -> Result<AutomationTarget, String> {
    let text = text.trim();
    let (kind, rest) = text
        .split_once(char::is_whitespace)
        .map_or((text, ""), |(kind, rest)| (kind, rest.trim()));
    let words: Vec<&str> = rest.split_whitespace().collect();
    match (kind, words.as_slice()) {
        ("volume", []) => Ok(AutomationTarget::Volume),
        ("playback_rate", []) => Ok(AutomationTarget::PlaybackRate),
        ("transposition", []) => Ok(AutomationTarget::Transposition),
        ("effect_param", [slot, index]) => Ok(AutomationTarget::EffectParam {
            slot: small("Slot", slot)?,
            index: small("Parameter index", index)?,
        }),
        ("send_level", [_, ..]) => Ok(AutomationTarget::SendLevel {
            target_bus: rest.to_string(),
        }),
        ("layer_volume", [layer]) => Ok(AutomationTarget::LayerVolume {
            layer: small("Layer", layer)?,
        }),
        ("layer_playback_rate", [layer]) => Ok(AutomationTarget::LayerPlaybackRate {
            layer: small("Layer", layer)?,
        }),
        ("bus_volume" | "bus_send_level" | "bus_effect_param", _) => Err(format!(
            "'{text}' drives a bus every instance shares, which an event cannot do."
        )),
        _ => Err(format!(
            "'{text}' is not a target: use volume, playback_rate, transposition, effect_param <slot> <index>, send_level <bus>, layer_volume <layer> or layer_playback_rate <layer>."
        )),
    }
}

fn small(field: &str, text: &str) -> Result<u8, String> {
    text.parse()
        .map_err(|_| format!("{field} '{text}' is not a number from 0 to 255."))
}

/// A curve as the panel's field spells it: `x:y` pairs in a comma list.
pub(super) fn points_text(points: &[(f32, f32)]) -> String {
    let pairs: Vec<String> = points.iter().map(|(x, y)| format!("{x}:{y}")).collect();
    pairs.join(", ")
}

pub(super) fn parse_points(text: &str) -> Result<Vec<(f32, f32)>, String> {
    let number = |value: &str| {
        let value = value.trim();
        value
            .parse::<f32>()
            .map_err(|_| format!("'{value}' is not a number."))
    };
    text.split(',')
        .map(|pair| {
            let (x, y) = pair
                .split_once(':')
                .ok_or_else(|| format!("'{}' is not x:y.", pair.trim()))?;
            Ok((number(x)?, number(y)?))
        })
        .collect()
}

/// The value at which `target` leaves the sound as it is.
pub(super) fn rest_value(target: &AutomationTarget) -> f32 {
    match target {
        AutomationTarget::Transposition | AutomationTarget::EffectParam { .. } => 0.0,
        _ => 1.0,
    }
}

/// A new curve: flat at rest across everything the parameter can be.
pub(super) fn new_curve(
    event: &AudioEventDefinition,
    parameter: &str,
    target: &AutomationTarget,
) -> Vec<(f32, f32)> {
    let [low, high] = parameter_axis(event, parameter).range;
    let rest = rest_value(target);
    vec![(low as f32, rest), (high as f32, rest)]
}

/// What the event's own checks let through and the runtime refuses when it
/// applies the curve: each of these fails every update of a playing instance.
pub(super) fn target_problems(event: &AudioEventDefinition) -> Vec<Diagnostic> {
    let mut problems = Vec::new();
    for (index, automation) in event.automation.iter().enumerate() {
        let field = format!("automation[{index}].target");
        let mut problem = |message: String| problems.push(Diagnostic::error(Some(&field), message));
        match &automation.target {
            AutomationTarget::EffectParam { slot, .. } if usize::from(*slot) >= MAX_EFFECTS => {
                problem(format!(
                    "a bus has effect slots 0 to {}; there is no slot {slot}.",
                    MAX_EFFECTS - 1
                ));
            }
            AutomationTarget::SendLevel { target_bus } => {
                if *target_bus == event.bus {
                    problem(format!("bus '{target_bus}' cannot send to itself."));
                } else if event.bus == MASTER_BUS {
                    problem(format!(
                        "the {MASTER_BUS} bus has no sends, so this event cannot drive one."
                    ));
                }
                if automation.points().iter().any(|(_, level)| *level < 0.0) {
                    problem("a send level cannot be negative.".to_string());
                }
            }
            _ => {}
        }
    }
    problems
}

/// A text that does not decode is the event check's to report.
fn check_automation(text: &str) -> Vec<Diagnostic> {
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    let mut diagnostics = target_problems(&event);
    diagnostics.extend(bus_reference_diagnostics(
        "automation.target",
        event
            .automation
            .iter()
            .filter_map(|automation| match &automation.target {
                AutomationTarget::SendLevel { target_bus } => Some(target_bus.as_str()),
                _ => None,
            }),
    ));
    diagnostics
}

fn shape_name(shape: CurveShape) -> &'static str {
    SHAPES
        .iter()
        .find(|(_, known, _)| *known == shape)
        .map_or("", |(_, _, name)| name)
}

/// One line of the panel's list.
pub(super) fn automation_line(index: usize, automation: &Automation) -> String {
    format!(
        "{index}: {} -> {}, {}, {} points",
        automation.parameter,
        target_text(&automation.target),
        shape_name(automation.shape),
        automation.points().len()
    )
}

/// What the whole numbers on a labeled parameter's axis stand for.
pub(super) fn label_note(event: &AudioEventDefinition, automation: &Automation) -> String {
    let parameter = event
        .parameters
        .iter()
        .find(|known| known.name == automation.parameter);
    match parameter.map(|known| &known.kind) {
        Some(ParameterKind::Labeled { labels, .. }) => labels
            .iter()
            .enumerate()
            .map(|(index, label)| format!("{index} = {label}"))
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

#[derive(Default)]
struct AutomationPanel {
    row: usize,
    parameter: String,
    target: String,
    points: String,
    curve: AutomationCurve,
}

impl AutomationPanel {
    /// Bring the panel up to the document. `fields` also replaces what is typed
    /// with what the row holds, which a refused edit must not.
    fn show(&mut self, host: &mut PanelHost<'_>, fields: bool) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        let lines: Vec<String> = event
            .automation
            .iter()
            .enumerate()
            .map(|(index, automation)| automation_line(index, automation))
            .collect();
        host.set_text(LIST, &lines.join("\n"))?;
        self.row = self.row.min(event.automation.len().saturating_sub(1));
        let automation = event.automation.get(self.row);
        if let (true, Some(automation)) = (fields, automation) {
            self.parameter = automation.parameter.clone();
            self.target = target_text(&automation.target);
            self.points = points_text(automation.points());
            host.set_text(ROW, &self.row.to_string())?;
            host.set_text(PARAMETER, &self.parameter)?;
            host.set_text(TARGET, &self.target)?;
            host.set_text(POINTS, &self.points)?;
        }
        let refused = self
            .curve
            .show(automation.map(|automation| automation_curve(&event, automation)))?;
        let note = refused
            .map(|reason| format!("Edit this curve as text: {reason}"))
            .or_else(|| automation.map(|automation| label_note(&event, automation)))
            .unwrap_or_default();
        host.set_text(NOTE, &note)?;
        self.curve.present(host.presentation)
    }

    fn field(&mut self, host: &mut PanelHost<'_>, id: &str, text: String) -> Result<(), String> {
        match id {
            ROW if !text.trim().is_empty() => match text.trim().parse() {
                Ok(row) => {
                    self.row = row;
                    return self.show(host, true);
                }
                Err(_) => host.document.report(Diagnostic::error(
                    None,
                    format!("'{text}' is not a row of the list."),
                )),
            },
            PARAMETER => self.parameter = text,
            TARGET => self.target = text,
            POINTS => self.points = text,
            _ => {}
        }
        Ok(())
    }

    fn add(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let target = parse_target(&self.target)?;
        let parameter = self.parameter.clone();
        let mut added = 0;
        let saved = write_event(host.document, "Add Automation", |event| {
            let points = new_curve(event, &parameter, &target);
            let automation =
                Automation::new(parameter, target, points).map_err(|error| error.to_string())?;
            event.automation.push(automation);
            added = event.automation.len() - 1;
            Ok(())
        })?;
        if saved {
            self.row = added;
            self.show(host, true)?;
        }
        Ok(())
    }

    fn set(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let target = parse_target(&self.target)?;
        let points = parse_points(&self.points)?;
        let parameter = self.parameter.clone();
        let row = self.row;
        let saved = write_event(host.document, "Edit Automation", |event| {
            let automation = event
                .automation
                .get_mut(row)
                .ok_or("There is no automation to edit.")?;
            let shape = automation.shape;
            *automation =
                Automation::new(parameter, target, points).map_err(|error| error.to_string())?;
            automation.shape = shape;
            Ok(())
        })?;
        if saved {
            self.show(host, true)?;
        }
        Ok(())
    }

    fn remove(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let row = self.row;
        let saved = write_event(host.document, "Remove Automation", |event| {
            if row >= event.automation.len() {
                return Err("There is no automation to remove.".to_string());
            }
            event.automation.remove(row);
            Ok(())
        })?;
        if saved {
            self.show(host, true)?;
        }
        Ok(())
    }

    fn set_shape(&mut self, host: &mut PanelHost<'_>, shape: CurveShape) -> Result<(), String> {
        let row = self.row;
        let saved = write_event(
            host.document,
            CurveEditKind::Interpolation.label(),
            |event| {
                event
                    .automation
                    .get_mut(row)
                    .ok_or("There is no curve to shape.")?
                    .shape = shape;
                Ok(())
            },
        )?;
        if saved {
            self.show(host, true)?;
        }
        Ok(())
    }

    /// Write a finished gesture. A refused one puts the curve back as the
    /// document still holds it.
    fn commit(
        &mut self,
        host: &mut PanelHost<'_>,
        edit: CurveEdit<CurveShape>,
    ) -> Result<(), String> {
        host.document.clear_diagnostics();
        let row = self.row;
        let points = edit
            .points
            .iter()
            .map(|point| (point.x as f32, point.y as f32))
            .collect();
        let saved = write_event(host.document, edit.kind.label(), |event| {
            let automation = event
                .automation
                .get_mut(row)
                .ok_or("There is no curve to edit.")?;
            let shape = automation.shape;
            *automation = Automation::new(
                automation.parameter.clone(),
                automation.target.clone(),
                points,
            )
            .map_err(|error| error.to_string())?;
            automation.shape = shape;
            Ok(())
        });
        if !matches!(saved, Ok(true)) {
            self.curve.restore(edit.previous)?;
            self.curve.present(host.presentation)?;
            return saved.map(|_| ());
        }
        self.show(host, true)
    }
}

impl AudioPanel for AutomationPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        self.show(host, true)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if let Some(text) = action_text(&action)? {
            return self.field(host, id, text);
        }
        match self.curve.action(id, &action)? {
            CurveOutcome::Unrelated => {}
            CurveOutcome::Redraw => return self.curve.present(host.presentation),
            CurveOutcome::Edit(edit) => return self.commit(host, edit),
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        host.document.clear_diagnostics();
        if let Some((_, shape, _)) = SHAPES.iter().find(|(button, _, _)| *button == id) {
            return self.set_shape(host, *shape);
        }
        match id {
            ADD => self.add(host),
            SET => self.set(host),
            REMOVE => self.remove(host),
            _ => Ok(()),
        }
    }
}
