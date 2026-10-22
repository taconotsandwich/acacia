#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowScroll {
    pub pinned: bool,
    pub rows: usize,
}

impl Default for FollowScroll {
    fn default() -> Self {
        Self {
            pinned: true,
            rows: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Event {
    Rows,
    Scrolled,
    Geometry,
}

impl FollowScroll {
    /// Offsets follow the native list convention: zero at the top, negative
    /// below it. Small rounding changes at the bottom retain live following.
    pub fn transition(
        &mut self,
        event: Event,
        rows: usize,
        offset: f32,
        visible: f32,
        content: f32,
    ) -> Option<f32> {
        let bottom = (visible - content).min(0.0);
        let grew = rows > self.rows;
        self.rows = rows;
        match event {
            Event::Scrolled => {
                self.pinned = offset <= bottom + 4.0;
                None
            }
            Event::Rows if grew && self.pinned => Some(bottom),
            Event::Geometry if self.pinned => Some(bottom),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "tests/follow_scroll/mod.rs"]
mod tests;
