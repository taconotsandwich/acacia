use super::GameViewError;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", content = "value", rename_all = "kebab-case", deny_unknown_fields)]
pub enum GameViewScale {
    #[default]
    Fit,
    IntegerFit,
    Pixels(f32),
}

impl GameViewScale {
    pub fn validate(self) -> Result<(), GameViewError> {
        match self {
            Self::Fit | Self::IntegerFit => Ok(()),
            Self::Pixels(value) if value.is_finite() && value > 0.0 && value <= 5.0 => Ok(()),
            _ => Err(GameViewError::InvalidScale),
        }
    }
}

/// Frame geometry in physical pixels. Only this presentation transform zooms
/// or pans; its buffer size is already resolved from the stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameViewTransform {
    pub size: [f32; 2],
    pub offset: [f32; 2],
    pub pan: [f32; 2],
    factor: f32,
}

impl GameViewTransform {
    pub fn fit(panel: [f32; 2], buffer: (u32, u32)) -> f32 {
        (panel[0] / buffer.0.max(1) as f32).min(panel[1] / buffer.1.max(1) as f32)
    }

    pub fn integer_fit(panel: [f32; 2], buffer: (u32, u32)) -> f32 {
        Self::fit(panel, buffer).floor().max(1.0)
    }

    pub fn new(panel: [f32; 2], buffer: (u32, u32), scale: GameViewScale, pan: [f32; 2]) -> Self {
        let factor = match scale {
            GameViewScale::Fit => Self::fit(panel, buffer),
            GameViewScale::IntegerFit => Self::integer_fit(panel, buffer),
            GameViewScale::Pixels(value) => value,
        };
        let buffer = [buffer.0.max(1) as f32, buffer.1.max(1) as f32];
        let size = buffer.map(|value| value * factor);
        let limit = [0, 1].map(|axis| ((size[axis] - panel[axis]) / 2.0).max(0.0));
        let pan = [0, 1].map(|axis| pan[axis].clamp(-limit[axis], limit[axis]));
        let offset = [0, 1].map(|axis| (panel[axis] - size[axis]) / 2.0 + pan[axis]);
        Self {
            size,
            offset,
            pan,
            factor,
        }
    }

    pub fn point(self, panel_point: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|axis| (panel_point[axis] - self.offset[axis]) / self.factor)
    }
}
