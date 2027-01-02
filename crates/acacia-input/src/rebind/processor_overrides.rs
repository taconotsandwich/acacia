use acacia_core::Vector2;
use acacia_core::engine::ToGlam;

use crate::mapping::Binding;
use crate::processor::Processor;
use crate::types::InputValueKind;

/// How one user's values of one action are processed on top of its authored
/// processors: the sensitivity, invert and dead zone settings of an options
/// menu. The authored action map never changes; the user's maps carry these.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct InputProcessorOverrides {
    /// Multiplies an Axis action's value by `x`, or a Vector2 action's value
    /// by each component, after every authored processor. Each component is
    /// finite and above zero.
    pub scale: Vector2,
    /// Negates an Axis action's value, or a Vector2 action's x, after every
    /// authored processor.
    pub invert_x: bool,
    /// Negates a Vector2 action's y, after every authored processor.
    pub invert_y: bool,
    /// Replaces the inner bound of every authored `Deadzone` and
    /// `StickDeadzone` processor on the action's bindings; a binding with
    /// neither keeps none. From zero up to, not including, one.
    pub deadzone: Option<f32>,
}

impl InputProcessorOverrides {
    /// Replaces [`Self::scale`].
    pub fn with_scale(mut self, scale: Vector2) -> Self {
        self.scale = scale;
        self
    }

    /// Replaces [`Self::invert_x`].
    pub fn with_invert_x(mut self, invert_x: bool) -> Self {
        self.invert_x = invert_x;
        self
    }

    /// Replaces [`Self::invert_y`].
    pub fn with_invert_y(mut self, invert_y: bool) -> Self {
        self.invert_y = invert_y;
        self
    }

    /// Replaces [`Self::deadzone`].
    pub fn with_deadzone(mut self, deadzone: f32) -> Self {
        self.deadzone = Some(deadzone);
        self
    }
}

impl Default for InputProcessorOverrides {
    fn default() -> Self {
        Self {
            scale: Vector2::ONE,
            invert_x: false,
            invert_y: false,
            deadzone: None,
        }
    }
}

impl InputProcessorOverrides {
    /// Whether the scale is finite and above zero and the dead zone, if
    /// any, is within `0..1`.
    pub(crate) fn fits(&self) -> bool {
        self.scale.is_finite()
            && self.scale.to_glam().cmpgt(Vector2::ZERO.to_glam()).all()
            && self.deadzone.is_none_or(|deadzone| (0.0..1.0).contains(&deadzone))
    }

    /// Changes one binding of an action whose values are `kind`: the dead
    /// zone in place, then one scale appended after the authored chain. A
    /// `StickDeadzone` whose outer bound the new inner bound reaches keeps 1
    /// as its outer bound.
    pub(crate) fn apply(&self, kind: &InputValueKind, binding: &mut Binding) {
        if let Some(deadzone) = self.deadzone {
            for processor in &mut binding.processors {
                match processor {
                    Processor::Deadzone(min) => *min = deadzone,
                    Processor::StickDeadzone { min, max } => {
                        *min = deadzone;
                        if *max <= deadzone {
                            *max = 1.0;
                        }
                    }
                    _ => {}
                }
            }
        }
        let signed = |scale: f32, invert: bool| if invert { -scale } else { scale };
        match kind {
            InputValueKind::Axis => binding
                .processors
                .push(Processor::Scale(signed(self.scale.x, self.invert_x))),
            InputValueKind::Vector2 => binding.processors.push(Processor::ScaleVector2 {
                x: signed(self.scale.x, self.invert_x),
                y: signed(self.scale.y, self.invert_y),
            }),
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "../tests/rebind/processor_overrides.rs"]
mod tests;
