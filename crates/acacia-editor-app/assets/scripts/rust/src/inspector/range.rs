//! The slider beside a number field that a `Range` bounds, dragged as Slint's
//! fluent Slider is: a press on the track moves the value there, a press on
//! the knob holds it until the pointer moves, and the value commits when the
//! press ends. The field beside it still takes a typed value.

use std::collections::BTreeMap;

use acacia_editor::presentation::inspector::InspectorRow;
use acacia_editor::state::FieldRange;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiLengthPercentage, UiPointerButton,
    UiPropertyId, UiPropertyValue, UiPropertyValueData, UiValueData,
};
use acacia_ui_controls::value_edit::{ValueContext, ValueEdit, ValueEvent};

use crate::collection_elements::{CollectionElements, SetStyle};

/// The slider's id in the row template; its fill and knob add `-fill` and
/// `-knob`.
pub const ID: &str = "field-range";

#[derive(Clone, Default)]
pub struct Ranges {
    drag: Option<Drag>,
    /// The fill and knob of each shown slider, as `fill:<row>` and
    /// `knob:<row>`.
    parts: CollectionElements,
    /// Where each shown slider's knob sat when last measured, by row key.
    knobs: BTreeMap<String, [f32; 4]>,
}

#[derive(Clone)]
struct Drag {
    key: String,
    edit: ValueEdit,
    /// Where a press on the knob landed, which holds the value until the
    /// pointer leaves it.
    hold: Option<[f32; 2]>,
}

/// Whether `row` shows a slider: a single number its `Range` bounds.
pub fn shows(row: &InspectorRow) -> bool {
    row.hints.range.is_some() && matches!(row.editor_kind.as_str(), "text" | "int")
}

/// Where in its range the number `row` holds sits, from 0 to 1, read from
/// the row's raw value, which the text it shows may round.
pub fn fraction(row: &InspectorRow) -> f32 {
    let Some(range) = row.hints.range else {
        return 0.0;
    };
    let value = row.raw_value.trim().parse::<f64>().unwrap_or(range.min);
    acacia_ui_controls::fraction_of_value(range.min as f32, range.max as f32, value as f32)
}

/// The value `fraction` of the way through `range` names, as its field takes
/// it: a whole number for a whole-number field.
fn value_text(range: FieldRange, fraction: f32) -> String {
    let value = range.min + f64::from(fraction) * (range.max - range.min);
    if range.whole {
        format!("{}", value.round() as i64)
    } else {
        value.to_string()
    }
}

fn context(row: &InspectorRow) -> ValueContext<'_> {
    ValueContext {
        value: fraction(row),
        minimum: 0.0,
        maximum: 1.0,
        target: &row.stamp,
    }
}

impl Ranges {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.parts.poll(snapshot)
    }

    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        self.parts.clear(commands);
        self.knobs.clear();
        self.drag = None;
    }

    /// Reads where each shown knob sits, for a press to tell the knob from
    /// the track.
    pub fn measure(&mut self, snapshot: &UiPresentationSnapshot) {
        self.knobs = self
            .parts
            .iter()
            .filter_map(|(slot, element)| {
                let key = slot.strip_prefix("knob:")?;
                let rect = snapshot
                    .element(element)
                    .filter(|record| record.visible.get())?
                    .rect
                    .get()?;
                Some((
                    key.into(),
                    [rect.x, rect.y, rect.width.get(), rect.height.get()],
                ))
            })
            .collect();
    }

    /// Handles an event from `row`'s slider, answering the value to commit
    /// when the event ends a change. A drag previews without committing.
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        row: Option<&InspectorRow>,
        commands: &mut UiPresentationCommands,
    ) -> Option<String> {
        let Some((row, range)) = row
            .filter(|row| row.editable && shows(row))
            .and_then(|row| Some((row, row.hints.range?)))
        else {
            self.drag = None;
            return None;
        };
        let context = context(row);
        let drag = self.drag.as_mut().filter(|drag| drag.key == row.key);
        let fraction = match (event.what(), event.payload(), drag) {
            (
                (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End),
                _,
                _,
            ) => {
                self.drag = None;
                None
            }
            (
                (UiEventId::Change, UiEventPhase::End),
                Some(UiActionPayloadData::Value(value)),
                drag,
            ) if event.changed() == Some(UiPropertyId::VALUE) => {
                let Ok(UiValueData::Number(value)) = value.data() else {
                    return None;
                };
                match drag {
                    // The slider moved itself under a held press; it goes back.
                    Some(drag) if drag.hold.is_some() => {
                        commands.set_number(event.source(), context.value.into());
                        None
                    }
                    Some(drag) => {
                        drag.edit
                            .transition(ValueEvent::Move(value as f32), &context);
                        None
                    }
                    // A change no press made, such as an arrow key's step.
                    None => Some(value as f32).filter(|value| *value != context.value),
                }
            }
            (
                (UiEventId::Press, UiEventPhase::Start),
                Some(UiActionPayloadData::Pointer(pointer)),
                _,
            ) if pointer.button == UiPointerButton::Primary => {
                let point = [pointer.window_x, pointer.window_y];
                let on_knob = self
                    .knobs
                    .get(&row.key)
                    .is_some_and(|[x, y, width, height]| {
                        (*x..=x + width).contains(&point[0])
                            && (*y..=y + height).contains(&point[1])
                    });
                let mut edit = ValueEdit::default();
                edit.transition(ValueEvent::Begin(context.value), &context);
                self.drag = Some(Drag {
                    key: row.key.clone(),
                    edit,
                    hold: on_knob.then_some(point),
                });
                None
            }
            (
                (UiEventId::Hover, UiEventPhase::Update),
                Some(UiActionPayloadData::Pointer(pointer)),
                Some(drag),
            ) => {
                if drag.hold != Some([pointer.window_x, pointer.window_y]) {
                    drag.hold = None;
                }
                None
            }
            (
                (UiEventId::Press, UiEventPhase::End),
                Some(UiActionPayloadData::Pointer(pointer)),
                Some(_),
            ) if pointer.button == UiPointerButton::Primary => {
                let mut drag = self.drag.take()?;
                drag.edit.transition(ValueEvent::Release, &context).commit
            }
            _ => None,
        };
        fraction.map(|fraction| value_text(range, fraction))
    }

    /// Looks up the fill and knob of each slider in `rows`, the rows shown
    /// now, and moves them to where each value sits, or a drag's preview.
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        view: Option<UiElementId>,
        rows: &[&InspectorRow],
        refresh: bool,
    ) {
        let rows = rows
            .iter()
            .filter(|row| shows(row))
            .map(|row| {
                let preview = self
                    .drag
                    .as_ref()
                    .filter(|drag| drag.key == row.key && drag.edit.dragging)
                    .map(|drag| drag.edit.preview);
                (row.key.as_str(), preview.unwrap_or_else(|| fraction(row)))
            })
            .collect::<BTreeMap<_, _>>();
        if let Some(view) = view {
            for key in rows.keys() {
                for part in ["fill", "knob"] {
                    self.parts.request(
                        commands,
                        view,
                        format!("{part}:{key}"),
                        key,
                        &format!("{ID}-{part}"),
                        refresh,
                    );
                }
            }
        }
        self.parts.retain(commands, |slot, element, commands| {
            let Some((part, fraction)) = slot
                .split_once(':')
                .and_then(|(part, key)| Some((part, rows.get(key)?)))
            else {
                return false;
            };
            commands.set(
                element,
                acacia_ui_style::longhand_id(if part == "fill" { "width" } else { "left" })
                    .unwrap(),
                UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
                    UiLengthPercentage::percent(fraction * 100.0),
                )),
            );
            true
        });
    }
}
