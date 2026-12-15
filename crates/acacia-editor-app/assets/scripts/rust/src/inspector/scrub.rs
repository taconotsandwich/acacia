//! Horizontal pointer scrubbing on inspector scalar field labels (`#field-name`)
//! and vector/color channel axis badges (`#field-axis-0..3`). Focus is never
//! modified during a scrub, and release commits a single undoable `Draft`.

use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    },
    state::FieldRange,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIElementId, UIEventId, UIEventPhase, UIPointerButton, UIPointerButtons,
};
use acacia_ui_script::UIActionEvent;

use super::draft::{Draft, Edit, commit};

const DEADZONE_PX: f32 = 2.0;

#[derive(Clone)]
struct ActiveScrub {
    source: UIElementId,
    key: String,
    stamp: String,
    channel: Option<usize>,
    initial_text: String,
    current_value: f64,
    preview: Option<(f64, String)>,
    origin_x: f32,
    last_x: f32,
    started: bool,
    whole: bool,
    unsigned: bool,
    range: Option<FieldRange>,
    is_rgba: bool,
}

/// Active horizontal numeric scrubber state for the inspector panel.
#[derive(Clone, Default)]
pub struct Scrub {
    active: Option<ActiveScrub>,
}

/// Whether dragging `row`'s `#field-name` label scrubs a scalar number.
pub fn scalar_scrubbable(row: &InspectorRow) -> bool {
    if !row.editable {
        return false;
    }
    let kind = row.editor_kind.as_str();
    if matches!(kind, "int" | "node-asset-int") {
        return parse_number(&row.value).is_some() || parse_number(&row.raw_value).is_some();
    }
    kind == "text"
        && ((!row.raw_value.is_empty() && parse_number(&row.raw_value).is_some())
            || (row.hints.range.is_some() && parse_number(&row.value).is_some())
            || (row.field_key == "rotation" && parse_number(&row.value).is_some()))
}

/// Whether dragging `channel` on `row`'s `#field-axis-{0..3}` scrubs a component.
pub fn channel_scrubbable(row: &InspectorRow, channel: usize) -> bool {
    let count = match row.editor_kind.as_str() {
        "vec2" => 2,
        "vec3" | "euler" => 3,
        "vec4" | "quat" | "rgba" => 4,
        _ => 0,
    };
    if !row.editable || channel >= count {
        return false;
    }
    channel_text(row, channel).and_then(parse_number).is_some()
}

impl Scrub {
    pub fn clear(&mut self) {
        self.active = None;
    }

    pub fn preview_for(&self, key: &str) -> Option<(Option<usize>, f64, &str)> {
        let active = self.active.as_ref().filter(|active| active.key == key)?;
        let (value, text) = active.preview.as_ref()?;
        Some((active.channel, *value, text.as_str()))
    }

    pub fn preview_target(&self) -> Option<(&str, Option<usize>, &str)> {
        let active = self.active.as_ref()?;
        let (_, text) = active.preview.as_ref()?;
        Some((active.key.as_str(), active.channel, text.as_str()))
    }

    pub fn handle(
        &mut self,
        event: &UIActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let id = event.authored_id();
        if let Some(active) = &self.active
            && active.source == event.source()
            && matches!(
                event.what(),
                (UIEventId::Press, UIEventPhase::Cancel) | (UIEventId::Mount, UIEventPhase::End)
            )
        {
            self.active = None;
            return Some(Ok(()));
        }
        match (event.what(), event.payload()) {
            ((UIEventId::Press, UIEventPhase::Start), Some(UIActionPayloadData::Pointer(pointer)))
                if pointer.button == UIPointerButton::Primary =>
            {
                let channel = match id {
                    "field-name" => None,
                    "field-axis-0" => Some(0),
                    "field-axis-1" => Some(1),
                    "field-axis-2" => Some(2),
                    "field-axis-3" => Some(3),
                    _ => return None,
                };
                let key = event.item_text_key()?;
                let snapshot = session.read().snapshot;
                let structure = AssetStructurePanel::from_snapshot(&snapshot);
                let panel = InspectorPanel::from_snapshot(&snapshot, &structure);
                let row = panel.rows.iter().find(|row| row.key == key)?;
                let valid = match channel {
                    None => scalar_scrubbable(row),
                    Some(index) => channel_scrubbable(row, index),
                };
                if !valid {
                    return None;
                }
                let (start_value, initial_text) = start_value(row, channel)?;
                let unsigned = channel.is_none() && matches!(row.editor_kind.as_str(), "int" | "node-asset-int");
                let whole = unsigned
                    || row.hints.range.is_some_and(|range| range.whole)
                    || (channel.is_none()
                        && row.editor_kind == "text"
                        && row.hints.range.is_none()
                        && row.field_key != "rotation"
                        && !row.raw_value.is_empty()
                        && !row.value.contains('.')
                        && row.raw_value.trim().parse::<i64>().is_ok());
                self.active = Some(ActiveScrub {
                    source: event.source(),
                    key: row.key.clone(),
                    stamp: row.stamp.clone(),
                    channel,
                    initial_text,
                    current_value: start_value,
                    preview: None,
                    origin_x: pointer.window_x,
                    last_x: pointer.window_x,
                    started: false,
                    whole,
                    unsigned,
                    range: row.hints.range,
                    is_rgba: row.editor_kind == "rgba",
                });
                Some(Ok(()))
            }
            ((UIEventId::Hover, UIEventPhase::Update), Some(UIActionPayloadData::Pointer(pointer))) => {
                let active = self.active.as_mut().filter(|active| active.source == event.source())?;
                if !pointer.buttons.contains(UIPointerButtons::PRIMARY) {
                    return Some(Ok(()));
                }
                advance_scrub(active, pointer.window_x, event.modifiers());
                Some(Ok(()))
            }
            ((UIEventId::Press, UIEventPhase::End), Some(UIActionPayloadData::Pointer(pointer)))
                if pointer.button == UIPointerButton::Primary =>
            {
                if !self
                    .active
                    .as_ref()
                    .is_some_and(|active| active.source == event.source())
                {
                    return None;
                }
                let mut active = self.active.take().unwrap();
                if active.started && pointer.window_x != active.last_x {
                    advance_scrub(&mut active, pointer.window_x, event.modifiers());
                }
                let Some((_, value)) = active.preview else {
                    return Some(Ok(()));
                };
                if value == active.initial_text {
                    return Some(Ok(()));
                }
                let draft = Draft::new(
                    Edit::Field {
                        stamp: active.stamp,
                        channel: active.channel,
                    },
                    value,
                    active.initial_text,
                );
                Some(commit(session, draft))
            }
            _ => None,
        }
    }
}

fn advance_scrub(active: &mut ActiveScrub, window_x: f32, modifiers: UIActionModifiers) {
    if !active.started {
        let delta_origin = window_x - active.origin_x;
        if delta_origin.abs() < DEADZONE_PX {
            return;
        }
        active.started = true;
        active.last_x = active.origin_x + DEADZONE_PX * delta_origin.signum();
    }
    let dx = f64::from(window_x - active.last_x);
    active.last_x = window_x;
    if dx == 0.0 {
        return;
    }
    let mult = if modifiers.contains(UIActionModifiers::SHIFT) {
        10.0
    } else if modifiers.contains(UIActionModifiers::ALT) {
        0.1
    } else {
        1.0
    };
    let base_step = if active.whole {
        1.0
    } else if let Some(range) = active.range {
        ((range.max - range.min) / 200.0).max(1e-4)
    } else if active.is_rgba {
        0.01
    } else {
        0.05
    };
    let mut next = active.current_value + dx * base_step * mult;
    if let Some(range) = active.range {
        next = next.clamp(range.min, range.max);
    } else if active.is_rgba {
        next = next.clamp(0.0, if active.whole { 255.0 } else { 1.0 });
    } else if active.unsigned {
        next = next.max(0.0);
    }
    active.current_value = next;
    active.preview = Some((next, format_value(next, active.whole)));
}

fn format_value(value: f64, whole: bool) -> String {
    if whole {
        return format!("{}", value.round() as i64);
    }
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if rounded.abs() < 5.0e-5 {
        return String::from("0");
    }
    let text = format!("{rounded:.4}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        String::from("0")
    } else {
        trimmed.to_owned()
    }
}

fn parse_number(text: &str) -> Option<f64> {
    let parsed = text.trim().parse::<f64>().ok()?;
    parsed.is_finite().then_some(parsed)
}

fn channel_text(row: &InspectorRow, channel: usize) -> Option<&str> {
    match channel {
        0 => Some(row.value_x.as_str()),
        1 => Some(row.value_y.as_str()),
        2 => Some(row.value_z.as_str()),
        3 => Some(row.value_w.as_str()),
        _ => None,
    }
}

fn start_value(row: &InspectorRow, channel: Option<usize>) -> Option<(f64, String)> {
    match channel {
        None => {
            let numeric = (!row.raw_value.is_empty())
                .then(|| parse_number(&row.raw_value))
                .flatten()
                .or_else(|| parse_number(&row.value))?;
            Some((numeric, row.value.clone()))
        }
        Some(index) => {
            let text = channel_text(row, index)?;
            Some((parse_number(text)?, text.to_owned()))
        }
    }
}
