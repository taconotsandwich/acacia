use acacia_ui::script::{UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_controls::follow_scroll::{Event, FollowScroll};

use crate::elements::Elements;

#[derive(Clone, Default)]
pub(super) struct LogFollow {
    state: FollowScroll,
    geometry: Option<[f32; 3]>,
    offset: [f32; 2],
    pending: Option<f32>,
}

impl LogFollow {
    pub fn observe(&mut self, snapshot: &UiPresentationSnapshot, elements: &Elements) -> bool {
        let Some(record) = elements
            .get("logs")
            .and_then(|element| snapshot.element(element))
        else {
            return false;
        };
        let Some(rect) = record
            .rect
            .get()
            .filter(|rect| record.visible.get() && rect.height.get() > 0.0)
        else {
            self.geometry = None;
            return false;
        };
        self.offset = [record.scroll_x, record.scroll_y];
        let geometry = [
            rect.height.get(),
            record.scroll_extent_y.get(),
            rect.width.get(),
        ];
        if self.geometry != Some(geometry) {
            self.geometry = Some(geometry);
            self.transition(Event::Geometry, self.state.rows);
        }
        self.pending.is_some()
    }

    pub fn scrolled(&mut self) {
        self.transition(Event::Scrolled, self.state.rows);
        if !self.state.pinned {
            self.pending = None;
        }
    }

    fn transition(&mut self, event: Event, rows: usize) {
        let Some([height, extent, _]) = self.geometry else {
            return;
        };
        if let Some(offset) =
            self.state
                .transition(event, rows, -self.offset[1], height, height + extent)
        {
            self.pending = Some(-offset);
        }
    }

    pub fn publish(
        &mut self,
        rows: usize,
        commands: &mut UiPresentationCommands,
        elements: &Elements,
    ) {
        self.transition(Event::Rows, rows);
        if let (Some(offset), Some(logs)) = (self.pending.take(), elements.get("logs")) {
            if offset != self.offset[1] {
                commands.set_scroll_offset(logs, [self.offset[0], offset]);
            }
        }
    }
}
