use super::DockState;
use crate::dock::model::DropPosition;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockWindow {
    Main,
    Floating(String),
}

#[derive(Clone, Debug)]
pub struct PanelDrag {
    pub source: DockWindow,
    pub panel: String,
    pub position: [f32; 2],
    pub target: Option<(usize, DropPosition)>,
    pub target_rect: Option<[f32; 4]>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PanelDrop {
    None,
    Docked { close_window: Option<String> },
    CreateWindow(String),
}

impl DockState {
    pub fn panel_drag(&self) -> Option<&PanelDrag> {
        self.drag.as_ref()
    }

    pub fn begin_panel_drag(&mut self, source: DockWindow, panel: &str) -> bool {
        if self.drag.is_some() || !self.is_panel_mounted(panel) {
            return false;
        }
        match &source {
            DockWindow::Main if self.is_floating(panel) => return false,
            DockWindow::Floating(id) if id != panel || !self.is_floating(panel) => return false,
            _ => {}
        }
        self.drag = Some(PanelDrag {
            source,
            panel: panel.into(),
            position: [0.0; 2],
            target: None,
            target_rect: None,
        });
        true
    }

    /// The frontend reports coordinates in the main window's logical space.
    pub fn move_panel_drag(&mut self, source: &DockWindow, position: [f32; 2]) {
        if !position.into_iter().all(f32::is_finite) {
            return;
        }
        let Some(drag) = self.drag.as_ref().filter(|drag| &drag.source == source) else {
            return;
        };
        let (x, y) = self.window_to_area(position[0], position[1]);
        let target = self.leaf_at(x, y).and_then(|leaf| {
            self.hover_zone_for_panel(leaf, &drag.panel, x, y)
                .map(|zone| (leaf, zone))
        });
        let target_rect = target
            .and_then(|(leaf, _)| self.leaf_rect(leaf))
            .map(|(x, y, w, h)| [x + self.area_origin.0, y + self.area_origin.1, w, h]);
        let drag = self.drag.as_mut().expect("active drag");
        drag.position = position;
        drag.target = target;
        drag.target_rect = target_rect;
    }

    pub fn cancel_panel_drag(&mut self, source: &DockWindow) -> bool {
        if !self
            .drag
            .as_ref()
            .is_some_and(|drag| &drag.source == source)
        {
            return false;
        }
        self.drag = None;
        true
    }

    pub fn finish_panel_drag(&mut self, source: &DockWindow, position: [f32; 2]) -> PanelDrop {
        if !self
            .drag
            .as_ref()
            .is_some_and(|drag| &drag.source == source)
        {
            return PanelDrop::None;
        }
        if !position.into_iter().all(f32::is_finite) {
            self.drag = None;
            return PanelDrop::None;
        }
        self.move_panel_drag(source, position);
        let drag = self.drag.take().expect("active drag");
        if !self.is_panel_mounted(&drag.panel) {
            return PanelDrop::None;
        }
        if let Some((leaf, zone)) = drag.target {
            let was_floating = self.is_floating(&drag.panel);
            if was_floating {
                self.floating.retain(|panel| panel != &drag.panel);
                self.floating_origin.remove(&drag.panel);
            }
            self.drop_panel_zone(leaf, &drag.panel, zone);
            PanelDrop::Docked {
                close_window: was_floating.then_some(drag.panel),
            }
        } else if self.float_panel(&drag.panel) {
            PanelDrop::CreateWindow(drag.panel)
        } else {
            PanelDrop::None
        }
    }
}

#[cfg(test)]
#[path = "../../tests/dock/drag.rs"]
mod tests;
