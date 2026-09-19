//! Image preview zoom, pan and contained-image picking without a UI toolkit.

#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub identity: String,
    pub scale: f32,
    pub pan: [f32; 2],
    pub last: Option<[f32; 2]>,
    pub dragged: bool,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            identity: String::new(),
            scale: 1.0,
            pan: [0.0; 2],
            last: None,
            dragged: false,
        }
    }
}

pub struct Context<'a> {
    pub identity: &'a str,
    pub viewport: [f32; 2],
    pub image: [f32; 2],
    pub selectable: bool,
}

pub enum Event {
    Sync,
    Reset,
    Zoom(f32),
    Press([f32; 2]),
    Move([f32; 2]),
    Release([f32; 2]),
    Cancel,
}

impl Preview {
    pub fn transition(&mut self, event: Event, context: &Context<'_>) -> Option<[f32; 2]> {
        if self.identity != context.identity {
            *self = Self {
                identity: context.identity.to_owned(),
                ..Self::default()
            };
        }
        let mut pick = None;
        match event {
            Event::Reset => {
                self.scale = 1.0;
                self.pan = [0.0; 2];
                self.last = None;
                self.dragged = false;
            }
            Event::Zoom(factor) if factor.is_finite() && factor > 0.0 => {
                self.scale = (self.scale * factor).clamp(1.0, 8.0);
            }
            Event::Press(position) => {
                self.last = Some(position);
                self.dragged = false;
            }
            Event::Move(position) if self.scale > 1.0 => {
                if let Some(last) = self.last.replace(position) {
                    self.pan[0] += position[0] - last[0];
                    self.pan[1] += position[1] - last[1];
                    self.dragged = true;
                } else {
                    self.last = None;
                }
            }
            Event::Release(position) => {
                if self.last.take().is_some() && !self.dragged && context.selectable {
                    pick = self.pick(position, context);
                }
            }
            Event::Cancel => {
                self.last = None;
                self.dragged = false;
            }
            _ => {}
        }
        for axis in 0..2 {
            let bound = (context.viewport[axis] * (self.scale - 1.0) / 2.0).max(0.0);
            self.pan[axis] = self.pan[axis].clamp(-bound, bound);
        }
        pick
    }

    fn pick(&self, position: [f32; 2], context: &Context<'_>) -> Option<[f32; 2]> {
        if context
            .image
            .iter()
            .chain(context.viewport.iter())
            .any(|size| !size.is_finite() || *size <= 0.0)
        {
            return None;
        }
        let fit = (context.viewport[0] / context.image[0])
            .min(context.viewport[1] / context.image[1])
            * self.scale;
        let mut normalized = [0.0; 2];
        for axis in 0..2 {
            let drawn = context.image[axis] * fit;
            let origin = (context.viewport[axis] - drawn) / 2.0 + self.pan[axis];
            normalized[axis] = (position[axis] - origin) / drawn;
            if !(0.0..=1.0).contains(&normalized[axis]) {
                return None;
            }
        }
        Some(normalized)
    }
}

#[cfg(test)]
#[path = "tests/preview.rs"]
mod tests;
