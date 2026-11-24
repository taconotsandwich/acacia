use super::*;

impl EditorShell {
    pub(super) fn poll_package_elements(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        found: &mut Vec<acacia_ui_api::UiElementId>,
    ) {
        #[cfg(feature = "editor-package-acacia-timeline")]
        {
            found.extend(self.timeline.poll(snapshot));
        }
        #[cfg(feature = "editor-package-acacia-animation2d")]
        {
            found.extend(self.animation.poll(snapshot));
        }
        #[cfg(feature = "editor-package-acacia-graph")]
        {
            found.extend(self.graph.poll(snapshot));
        }
        #[cfg(not(any(
            feature = "editor-package-acacia-timeline",
            feature = "editor-package-acacia-animation2d",
            feature = "editor-package-acacia-graph"
        )))]
        let _ = (snapshot, found);
    }

    pub(super) fn observe_graph(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        session: &SessionHandle,
        now: f64,
    ) -> bool {
        #[cfg(feature = "editor-package-acacia-graph")]
        let changed = self
            .graph
            .observe(snapshot, frames, &self.elements, session, now);
        #[cfg(not(feature = "editor-package-acacia-graph"))]
        let changed = false;
        #[cfg(not(feature = "editor-package-acacia-graph"))]
        let _ = (snapshot, frames, session, now);
        changed
    }

    pub(super) fn observe_package_panels(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        dock_frame: Option<&dock::DockFrame>,
        session: &SessionHandle,
        now: f64,
    ) -> bool {
        #[cfg(feature = "editor-package-acacia-timeline")]
        let timeline_changed = {
            let visible = dock_frame.as_ref().is_some_and(|frame| {
                frame
                    .leaves
                    .iter()
                    .any(|leaf| leaf.selected_panel == "timeline")
            });
            if let Some(result) =
                self.timeline
                    .observe(snapshot, frames, &self.elements, visible, session)
            {
                self.notifications.report(now, result);
                true
            } else {
                false
            }
        };
        #[cfg(not(feature = "editor-package-acacia-timeline"))]
        let timeline_changed = false;
        #[cfg(feature = "editor-package-acacia-animation2d")]
        let animation_changed = {
            let visible = dock_frame.as_ref().is_some_and(|frame| {
                frame
                    .leaves
                    .iter()
                    .any(|leaf| leaf.selected_panel == "animation")
            });
            self.animation
                .observe(snapshot, frames, &self.elements, visible, session)
                | self.animation.update(visible, now, session)
        };
        #[cfg(not(feature = "editor-package-acacia-animation2d"))]
        let animation_changed = false;
        #[cfg(not(any(
            feature = "editor-package-acacia-timeline",
            feature = "editor-package-acacia-animation2d"
        )))]
        let _ = (snapshot, frames, dock_frame, session, now);
        timeline_changed || animation_changed
    }
}
