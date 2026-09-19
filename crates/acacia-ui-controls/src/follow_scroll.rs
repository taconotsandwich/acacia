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
mod tests {
    use super::*;

    #[test]
    fn selection_refresh_does_not_scroll_and_new_rows_respect_the_reader() {
        let mut state = FollowScroll::default();
        assert_eq!(
            state.transition(Event::Rows, 20, 0.0, 100.0, 400.0),
            Some(-300.0)
        );
        assert_eq!(
            state.transition(Event::Rows, 20, -300.0, 100.0, 400.0),
            None
        );
        state.transition(Event::Scrolled, 20, -100.0, 100.0, 400.0);
        assert_eq!(
            state.transition(Event::Rows, 21, -100.0, 100.0, 420.0),
            None
        );
        state.transition(Event::Scrolled, 21, -317.0, 100.0, 420.0);
        assert_eq!(
            state.transition(Event::Rows, 22, -317.0, 100.0, 440.0),
            Some(-340.0)
        );
    }

    #[test]
    fn short_lists_follow_when_they_grow_beyond_the_viewport() {
        let mut state = FollowScroll::default();
        state.transition(Event::Scrolled, 2, 0.0, 100.0, 40.0);
        assert!(state.pinned);
        assert_eq!(
            state.transition(Event::Rows, 6, 0.0, 100.0, 120.0),
            Some(-20.0)
        );
        assert_eq!(
            state.transition(Event::Geometry, 6, -20.0, 80.0, 120.0),
            Some(-40.0)
        );
    }
}
