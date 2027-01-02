use acacia_ui_controls::follow_scroll::{Event, FollowScroll};
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::{element_layout_rect, element_scroll_extent};

use crate::presentation::shown;

#[derive(Clone, Default)]
pub(super) struct LogFollow {
    state: FollowScroll,
    geometry: Option<[f32; 3]>,
    offset: [f32; 2],
    pending: Option<f32>,
    /// Whether the list reported a scroll that is still to be judged.
    moved: bool,
}

impl LogFollow {
    pub fn observe(&mut self, doc: &Document<'_>) -> bool {
        let Some(el) = doc.get_element_by_id("logs") else {
            return false;
        };
        let Some(rect) = element_layout_rect(&el).filter(|rect| el.check_visibility(shown()) && rect.height > 0.0)
        else {
            // A list that is not shown has no rows to judge a move among, and
            // no reader moves it, so a move reported as it hid is forgotten.
            self.geometry = None;
            self.moved = false;
            return false;
        };
        let scroll = el.scroll_offset();
        let extent = element_scroll_extent(&el);
        let previous = std::mem::replace(&mut self.offset, [scroll.x, scroll.y]);
        let geometry = [rect.height, extent.y, rect.width];
        // A scroll is reported the frame it happens and shows here the frame
        // after, when rows may have arrived under it. Slint's `changed
        // viewport-y` judges a move at the offset it left among the rows of
        // its own frame, so a move that reached the end of the rows it moved
        // among, or of the rows there are now, keeps the list following.
        if std::mem::take(&mut self.moved) {
            let rows = self.state.rows;
            for seen in self.geometry.into_iter().chain([geometry]) {
                self.transition(Event::Scrolled, rows, seen);
                if self.state.pinned {
                    break;
                }
            }
            if !self.state.pinned {
                self.pending = None;
            }
        }
        // Rows that leave from under the list leave its offset past their
        // end, and the list pulls it back there unasked. Slint's `changed
        // viewport-y` judges that pull as any other move, so a list a reader
        // had moved up follows again from the end it was pulled to.
        if self.geometry.is_some() && previous[1] > geometry[1] && self.offset[1] == geometry[1] {
            self.transition(Event::Scrolled, self.state.rows, geometry);
        }
        if self.geometry != Some(geometry) {
            self.geometry = Some(geometry);
            self.transition(Event::Geometry, self.state.rows, geometry);
        }
        self.pending.is_some()
    }

    /// A move reported once the list was last seen hidden was made among rows
    /// no reader saw, so it is not judged against the rows it shows again.
    pub fn scrolled(&mut self) {
        self.moved = self.geometry.is_some();
    }

    fn transition(&mut self, event: Event, rows: usize, [height, extent, _]: [f32; 3]) {
        if let Some(offset) = self
            .state
            .transition(event, rows, -self.offset[1], height, height + extent)
        {
            self.pending = Some(-offset);
        }
    }

    pub fn publish(&mut self, rows: usize, doc: &Document<'_>) {
        if let Some(geometry) = self.geometry {
            self.transition(Event::Rows, rows, geometry);
        }
        if let (Some(offset), Some(logs)) = (self.pending.take(), doc.get_element_by_id("logs"))
            && offset != self.offset[1]
        {
            let _ = logs.set_scroll_offset([self.offset[0], offset].into());
        }
    }
}
