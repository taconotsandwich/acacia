use super::*;

impl acacia_script_rs::OnDisable for EditorShell {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
            self.dock.cancel(&mut dock);
        }
        self.asset_drag.cancel();
        let canvas = cx.entity();
        if let Some(mut thumbnails) = cx.resource_mut::<EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
        }
        if let Some(mut surfaces) = cx.resource_mut::<EditorSurfaces>() {
            surfaces.targets.retain(|target| target.canvas != canvas);
        }
        let session = cx.resource::<SessionHandle>().map(|handle| handle.clone());
        if let Some(session) = session {
            self.graph.cancel(&session);
            self.animation.cancel(&session);
            self.notifications
                .report(cx.elapsed(), self.timeline.cancel(&session));
            self.assets.cancel(&session);
            self.tree_drag.cancel(&session);
            self.viewport.release(&session);
            if let Some(mut commands) = cx.resource_mut::<WindowCommands>() {
                self.viewport.hold_cursor(&session, &mut commands);
            }
        }
    }
}

impl EditorShell {
    pub(super) fn update_surfaces(
        &self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        dock_frame: Option<&dock::DockFrame>,
    ) {
        let canvas = cx.entity();
        let targets: Vec<_> = cx
            .resource::<UiPresentationSnapshot>()
            .map(|snapshot| {
                SurfaceKind::ALL
                    .into_iter()
                    .filter_map(|(kind, name)| {
                        if !dock_frame.as_ref().is_some_and(|frame| {
                            frame
                                .leaves
                                .iter()
                                .any(|leaf| leaf.selected_panel == kind.panel())
                        }) {
                            return None;
                        }
                        let element = self.elements.get(name)?;
                        let record = snapshot.element(element)?;
                        if !record.visible.get() {
                            return None;
                        }
                        let rect = if matches!(
                            kind,
                            SurfaceKind::AssetPreview | SurfaceKind::AssetOverlay
                        ) {
                            snapshot
                                .element(self.elements.get("asset-preview-input")?)
                                .filter(|element| element.visible.get())?
                                .rect
                                .get()?
                        } else {
                            record.rect.get()?
                        };
                        Some(SurfaceTarget {
                            canvas,
                            element,
                            kind,
                            width: rect.width.get(),
                            height: rect.height.get(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(mut surfaces) = cx.resource_mut::<EditorSurfaces>() {
            surfaces.targets.retain(|target| target.canvas != canvas);
            surfaces.targets.extend(targets);
        }
        let targets = cx
            .resource::<UiPresentationSnapshot>()
            .map(|snapshot| {
                let project = session.read().snapshot.project_path.clone();
                let mut targets =
                    self.assets
                        .thumbnails(canvas, &snapshot, &self.elements, &project);
                targets.extend(self.inspector.fields.thumbnails(
                    canvas,
                    &snapshot,
                    &self.elements,
                    &project,
                ));
                targets.extend(self.viewport.tools.thumbnails(
                    canvas,
                    &snapshot,
                    &self.elements,
                    &project,
                ));
                targets
            })
            .unwrap_or_default();
        if let Some(mut thumbnails) = cx.resource_mut::<thumbnails::EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
            thumbnails.targets.extend(targets);
        }
    }
}
