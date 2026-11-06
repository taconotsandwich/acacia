use crate::{StepOp, normalize, parse_value, step_value};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValueEdit {
    pub dragging: bool,
    pub editing: bool,
    pub preview: f32,
    pub original: f32,
    pub target: String,
}

#[derive(Clone, Copy, Debug)]
pub enum ValueEvent<'a> {
    Begin(f32),
    Move(f32),
    Release,
    Cancel,
    OpenInput,
    Submit(&'a str),
    CloseInput,
    Step(StepOp),
}

pub struct ValueContext<'a> {
    pub value: f32,
    pub minimum: f32,
    pub maximum: f32,
    pub target: &'a str,
}

#[derive(Debug, Default, PartialEq)]
pub struct ValueEffect {
    pub moved: Option<f32>,
    pub commit: Option<f32>,
}

impl ValueEdit {
    pub fn transition(&mut self, event: ValueEvent<'_>, context: &ValueContext<'_>) -> ValueEffect {
        let mut effect = ValueEffect::default();
        let (min, max) = normalize(context.minimum, context.maximum);
        let matches = self.target == context.target;
        match event {
            ValueEvent::Begin(value) => {
                self.dragging = true;
                self.editing = false;
                self.original = context.value;
                self.target = context.target.to_owned();
                self.preview = value.clamp(min, max);
                effect.moved = Some(self.preview);
            }
            ValueEvent::Move(value) if self.dragging && matches => {
                self.preview = value.clamp(min, max);
                effect.moved = Some(self.preview);
            }
            ValueEvent::Release => {
                if self.dragging && matches {
                    effect.commit = changed_value(self.preview.clamp(min, max), context.value);
                }
                self.dragging = false;
            }
            ValueEvent::Cancel | ValueEvent::OpenInput => {
                if self.dragging && matches && self.preview != self.original {
                    effect.moved = Some(self.original);
                }
                self.dragging = false;
                self.editing = matches!(event, ValueEvent::OpenInput);
                self.target = context.target.to_owned();
            }
            ValueEvent::Submit(text) => {
                if self.editing && matches {
                    effect.commit = parse_value(text)
                        .and_then(|value| changed_value(value.clamp(min, max), context.value));
                }
                self.editing = false;
            }
            ValueEvent::CloseInput => self.editing = false,
            ValueEvent::Step(op) => {
                effect.commit =
                    changed_value(step_value(context.value, min, max, op), context.value);
            }
            ValueEvent::Move(_) => {}
        }
        effect
    }
}

fn changed_value(value: f32, current: f32) -> Option<f32> {
    (value.is_finite() && value != current).then_some(value)
}

#[cfg(test)]
#[path = "tests/value_edit.rs"]
mod tests;
