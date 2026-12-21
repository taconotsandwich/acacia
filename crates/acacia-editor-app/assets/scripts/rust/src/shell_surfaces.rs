use super::*;
use acacia_ui_mount::engine::element_layout_rect;

impl EditorShell {
    pub(super) fn update_surfaces(
        &self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        dock_frame: Option<&dock::DockFrame>,
    ) {
        let canvas = cx.entity();
        let doc = cx.ui_document(canvas);
        let targets: Vec<_> = SurfaceKind::ALL
            .into_iter()
            .filter_map(|(kind, name)| {
                if !dock_frame
                    .as_ref()
                    .is_some_and(|frame| frame.leaves.iter().any(|leaf| leaf.selected_panel == kind.panel()))
                {
                    return None;
                }
                let el = doc.get_element_by_id(name)?;
                if el.hidden() {
                    return None;
                }
                let rect = if kind == SurfaceKind::GameView {
                    element_layout_rect(&doc.get_element_by_id("game-stage")?)?
                } else if matches!(kind, SurfaceKind::AssetPreview | SurfaceKind::AssetOverlay) {
                    let input = doc.get_element_by_id("asset-preview-input")?;
                    (!input.hidden()).then(|| element_layout_rect(&input)).flatten()?
                } else {
                    element_layout_rect(&el)?
                };
                Some(SurfaceTarget {
                    canvas,
                    element: el.entity(),
                    kind,
                    width: rect.width,
                    height: rect.height,
                })
            })
            .collect();
        if let Some(mut surfaces) = cx.resource_mut::<EditorSurfaces>() {
            surfaces.targets.retain(|target| target.canvas != canvas);
            surfaces.targets.extend(targets);
        }
        let project = session.read().snapshot.project_path.clone();
        let mut targets = self.assets.thumbnails(&doc, &project);
        targets.extend(self.inspector.fields.thumbnails(&doc, &project));
        targets.extend(self.inspector.picker_icons.thumbnails(
            &doc,
            doc.get_element_by_id("component-options").map(|el| el.entity()),
            &project,
        ));
        targets.extend(self.hierarchy.icons.thumbnails(
            &doc,
            doc.get_element_by_id("hierarchy").map(|el| el.entity()),
            &project,
        ));
        targets.extend(self.viewport.tools.thumbnails(&doc, &project));
        for panel in self.panels.iter() {
            targets.extend(panel.thumbnails(&doc, session));
        }
        if let Some(mut thumbnails) = cx.resource_mut::<thumbnails::EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
            thumbnails.targets.extend(targets);
        }
    }
}
