use super::*;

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
                        let rect = if kind == SurfaceKind::GameView {
                            snapshot
                                .element(self.elements.get("game-stage")?)?
                                .rect
                                .get()?
                        } else if matches!(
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
                targets.extend(self.inspector.picker_icons.thumbnails(
                    canvas,
                    &snapshot,
                    self.elements.get("component-options"),
                    &project,
                ));
                targets.extend(self.hierarchy.icons.thumbnails(
                    canvas,
                    &snapshot,
                    self.elements.get("hierarchy"),
                    &project,
                ));
                targets.extend(self.viewport.tools.thumbnails(
                    canvas,
                    &snapshot,
                    &self.elements,
                    &project,
                ));
                #[cfg(feature = "editor-package-acacia-animation2d")]
                {
                    targets.extend(self.animation.thumbnails(
                        canvas,
                        &snapshot,
                        &session.read().snapshot,
                        &self.elements,
                    ));
                }
                targets
            })
            .unwrap_or_default();
        if let Some(mut thumbnails) = cx.resource_mut::<thumbnails::EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
            thumbnails.targets.extend(targets);
        }
    }
}
