//! The slider beside a number field that a `Range` bounds, dragged as Slint's
//! fluent Slider is: a press on the track moves the value there, a press on
//! the knob holds it until the pointer moves, and the value commits when the
//! press ends. The field beside it still takes a typed value.

use acacia_editor::presentation::inspector::InspectorRow;
use acacia_editor::state::FieldRange;
use acacia_ui_api::{UIEvent, UIPointerButton, UIPropertyId};
use acacia_ui_controls::value_edit::{ValueContext, ValueEdit, ValueEvent};
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::{element_layout_rect, set_element_number};

use crate::{presentation::shown, ui_event};

/// The slider's id in the row template.
pub const ID: &str = "field-range";

#[derive(Clone, Default)]
pub struct Ranges {
    drag: Option<Drag>,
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
    /// Handles an event from `row`'s slider, answering the value to commit
    /// when the event ends a change. A drag previews without committing.
    pub fn handle(&mut self, event: &UIEvent, row: Option<&InspectorRow>, doc: &Document<'_>) -> Option<String> {
        let Some((row, range)) = row
            .filter(|row| row.editable && shows(row))
            .and_then(|row| Some((row, row.hints.range?)))
        else {
            self.drag = None;
            return None;
        };
        let context = context(row);
        let drag = self.drag.as_mut().filter(|drag| drag.key == row.key);
        let fraction = match (event.event_type(), drag) {
            ("pointercancel", _) => {
                self.drag = None;
                None
            }
            ("input", drag) if event.subject() == UIPropertyId::VALUE.value() => {
                let value = ui_event::number(event)?;
                match drag {
                    // The slider moved itself under a held press; it goes back.
                    Some(drag) if drag.hold.is_some() => {
                        if let Some(el) = doc.get_element(event.target()) {
                            let _ = set_element_number(&el, context.value.into());
                        }
                        None
                    }
                    Some(drag) => {
                        drag.edit.transition(ValueEvent::Move(value as f32), &context);
                        None
                    }
                    // A change no press made, such as an arrow key's step.
                    None => Some(value as f32).filter(|value| *value != context.value),
                }
            }
            ("pointerdown", _) => {
                let pointer = event.as_pointer()?;
                if pointer.button != UIPointerButton::Primary {
                    return None;
                }
                let point = [pointer.client_x, pointer.client_y];
                let on_knob = doc
                    .get_element(event.target())
                    .filter(|el| el.check_visibility(shown()))
                    .and_then(|el| element_layout_rect(&el))
                    .is_some_and(|rect| {
                        let track_x = rect.x + 6.0;
                        let track_w = (rect.width - 12.0).max(0.0);
                        let x = track_x + track_w * context.value - 6.0;
                        let y = rect.y + rect.height * 0.5 - 6.0;
                        (x..=x + 12.0).contains(&point[0]) && (y..=y + 12.0).contains(&point[1])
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
            ("pointermove", Some(drag)) => {
                let pointer = event.as_pointer()?;
                if drag.hold != Some([pointer.client_x, pointer.client_y]) {
                    drag.hold = None;
                }
                None
            }
            ("pointerup", Some(_)) => {
                let pointer = event.as_pointer()?;
                if pointer.button != UIPointerButton::Primary {
                    return None;
                }
                let mut drag = self.drag.take()?;
                drag.edit.transition(ValueEvent::Release, &context).commit
            }
            _ => None,
        };
        fraction.map(|fraction| value_text(range, fraction))
    }

    pub fn preview(&self) -> Option<(&str, f32)> {
        self.drag
            .as_ref()
            .filter(|drag| drag.edit.dragging)
            .map(|drag| (drag.key.as_str(), drag.edit.preview))
    }
}
