use super::*;

pub(super) fn sync(
    selection: &AssetPreviewSelection,
    snapshot: &EditorPanelSnapshot,
    renderer: &mut ViewportRenderer,
    active_key: &mut Option<ViewportPreviewKey>,
) -> Result<Option<bool>, String> {
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-graph",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = snapshot
        .ik_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let key = ViewportPreviewKey::Ik {
            asset_id: view.asset_id,
            skeleton: view.skeleton,
            node: view.node.map(|node| node.to_string()),
            revision: view.revision,
            preview_revision: view.preview_revision,
        };
        if preview_content_matches(active_key.as_ref(), &key) {
            return Ok(Some(false));
        }
        let frame = !key.preserves_retarget_framing(active_key.as_ref());
        renderer.reload_world(&empty_viewport_preview_world("ik").world)?;
        renderer.set_selection(None);
        #[cfg(feature = "editor-package-acacia-ui")]
        renderer.set_ui_selection_highlight(None);
        if let Some(pose) = &view.pose {
            renderer.show_ik_pose(pose, frame);
        }
        *active_key = Some(key);
        return Ok(Some(true));
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = snapshot
        .motion_database_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let preview = view.preview.as_ref().ok();
        let key = ViewportPreviewKey::MotionDatabase {
            asset_id: view.asset_id,
            draft_revision: view.revision,
            preview_revision: preview.map_or(0, |preview| preview.revision),
        };
        if preview_content_matches(active_key.as_ref(), &key) {
            return Ok(Some(false));
        }
        let frame = !key.preserves_retarget_framing(active_key.as_ref());
        renderer.reload_world(&empty_viewport_preview_world("motion-database").world)?;
        renderer.set_selection(None);
        #[cfg(feature = "editor-package-acacia-ui")]
        renderer.set_ui_selection_highlight(None);
        if let Some(pose) = preview.and_then(|preview| preview.pose.as_ref().ok()) {
            renderer.show_retarget_pose(pose, frame);
        }
        *active_key = Some(key);
        return Ok(Some(true));
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = snapshot
        .pose_mask
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let running = snapshot
            .pose_preview
            .as_ref()
            .filter(|preview| preview.asset_id == view.asset_id)
            .and_then(|preview| Some((preview.frame.as_ref()?, preview.revision)));
        let pose = running
            .map(|(pose, _)| pose)
            .or(view.rest.as_ref())
            .filter(|pose| pose.parents.len() == view.bones.len());
        if let Some(pose) = pose {
            let weights: Vec<f64> = view.bones.iter().map(|bone| bone.weight).collect();
            let selected = view
                .bones
                .iter()
                .find(|bone| bone.selected)
                .map(|bone| bone.index);
            let key = ViewportPreviewKey::PoseMask {
                asset_id: view.asset_id,
                node: view.node.to_string(),
                weights: weights.iter().map(|weight| weight.to_bits()).collect(),
                selected,
                pose_revision: running.map(|(_, revision)| revision),
            };
            if preview_content_matches(active_key.as_ref(), &key) {
                return Ok(Some(false));
            }
            // An edit under a preview keeps the orbit; opening one frames it.
            let frame = !matches!(
                active_key,
                Some(
                    ViewportPreviewKey::PoseMask { asset_id, .. }
                        | ViewportPreviewKey::PoseGraph { asset_id, .. }
                ) if *asset_id == view.asset_id
            );
            renderer.reload_world(&empty_viewport_preview_world("pose-mask").world)?;
            renderer.set_selection(None);
            #[cfg(feature = "editor-package-acacia-ui")]
            renderer.set_ui_selection_highlight(None);
            renderer.show_bone_weights(pose, &weights, selected, frame);
            *active_key = Some(key);
            return Ok(Some(true));
        }
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = snapshot
        .montage_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let preview = view.preview.as_ref().ok();
        let key = ViewportPreviewKey::Montage {
            asset_id: view.asset_id,
            draft_revision: view.revision,
            preview_revision: preview.map_or(0, |preview| preview.revision),
        };
        if preview_content_matches(active_key.as_ref(), &key) {
            return Ok(Some(false));
        }
        let frame = !key.preserves_retarget_framing(active_key.as_ref());
        renderer.reload_world(&empty_viewport_preview_world("montage").world)?;
        renderer.set_selection(None);
        #[cfg(feature = "editor-package-acacia-ui")]
        renderer.set_ui_selection_highlight(None);
        if let Some(pose) = preview.and_then(|preview| preview.pose.as_ref().ok()) {
            renderer.show_retarget_pose(pose, frame);
        }
        *active_key = Some(key);
        return Ok(Some(true));
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = snapshot
        .pose_preview
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
        && let Some(pose) = &view.frame
    {
        let key = ViewportPreviewKey::PoseGraph {
            asset_id: view.asset_id,
            revision: view.revision,
        };
        if preview_content_matches(active_key.as_ref(), &key) {
            return Ok(Some(false));
        }
        // A pose moving under a preview keeps the orbit; opening one frames it.
        let frame = !matches!(
            active_key,
            Some(
                ViewportPreviewKey::PoseMask { asset_id, .. }
                    | ViewportPreviewKey::PoseGraph { asset_id, .. }
            ) if *asset_id == view.asset_id
        );
        renderer.reload_world(&empty_viewport_preview_world("pose-graph").world)?;
        renderer.set_selection(None);
        #[cfg(feature = "editor-package-acacia-ui")]
        renderer.set_ui_selection_highlight(None);
        renderer.show_pose_frame(pose, frame);
        *active_key = Some(key);
        return Ok(Some(true));
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = snapshot
        .retarget_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let rest = view
            .preview
            .is_none()
            .then(|| view.rest_pose_preview())
            .flatten();
        if view.preview.is_some() || rest.is_some() {
            let clip_id = view.preview.as_ref().map(|preview| preview.clip_id);
            let key = ViewportPreviewKey::Retarget {
                asset_id: view.asset_id,
                clip_id,
                source_skeleton: view.descriptor.source_skeleton,
                target_skeleton: view.descriptor.target_skeleton,
                draft_revision: view.revision,
                preview_revision: view.preview.as_ref().map_or(0, |preview| preview.revision),
            };
            if preview_content_matches(active_key.as_ref(), &key) {
                return Ok(Some(false));
            }
            let frame = !key.preserves_retarget_framing(active_key.as_ref());
            renderer.reload_world(&empty_viewport_preview_world("retarget").world)?;
            renderer.set_selection(None);
            #[cfg(feature = "editor-package-acacia-ui")]
            renderer.set_ui_selection_highlight(None);
            let pose = view
                .preview
                .as_ref()
                .and_then(|preview| preview.pose.as_ref().ok())
                .or(rest.as_ref());
            if let Some(pose) = pose {
                renderer.show_retarget_pose(pose, frame);
            }
            *active_key = Some(key);
            return Ok(Some(true));
        }
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(preview) =
        acacia_editor::presentation::clip_preview::selected_clip_preview(snapshot)
    {
        let Ok(pose) = &preview.frame.pose else {
            let empty = empty_viewport_preview_world("clip-error");
            if preview_content_matches(active_key.as_ref(), &empty.key) {
                return Ok(Some(false));
            }
            renderer.reload_world(&empty.world)?;
            renderer.set_selection(None);
            #[cfg(feature = "editor-package-acacia-ui")]
            renderer.set_ui_selection_highlight(None);
            *active_key = Some(empty.key);
            return Ok(Some(true));
        };
        let selected =
            acacia_editor::presentation::clip_preview::selected_clip_bone(snapshot, preview);
        let key = ViewportPreviewKey::Clip {
            asset_id: preview.asset_id.clone(),
            skeleton_id: preview.facts.skeleton_id,
            revision: preview.revision,
            selected,
        };
        if preview_content_matches(active_key.as_ref(), &key) {
            return Ok(Some(false));
        }
        let frame = !key.preserves_clip_framing(active_key.as_ref());
        renderer.reload_world(&empty_viewport_preview_world("clip").world)?;
        renderer.set_selection(None);
        #[cfg(feature = "editor-package-acacia-ui")]
        renderer.set_ui_selection_highlight(None);
        renderer.show_clip_pose(preview, pose, selected, frame);
        *active_key = Some(key);
        return Ok(Some(true));
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = &snapshot.skeleton_inspection {
        #[cfg(feature = "editor-package-acacia-ui")]
        renderer.set_ui_selection_highlight(None);
        let pose = match &view.data {
            Ok(pose) => pose,
            Err(_) => {
                let empty = empty_viewport_preview_world("skeleton-error");
                if preview_content_matches(active_key.as_ref(), &empty.key) {
                    return Ok(Some(false));
                }
                renderer.reload_world(&empty.world)?;
                renderer.set_selection(None);
                *active_key = Some(empty.key);
                return Ok(Some(true));
            }
        };
        let matching_structure = selection.asset_id == view.asset_id;
        let selected = selection
            .element_id
            .as_str()
            .strip_prefix("bone:")
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|index| matching_structure && *index < pose.bones.len());
        let mode = snapshot.presentation.skeleton_preview_mode;
        let key = ViewportPreviewKey::Skeleton {
            asset_id: view.asset_id.clone(),
            object_sha256: view.object_sha256.clone(),
            selected,
            mode,
        };
        if preview_content_matches(active_key.as_ref(), &key) {
            return Ok(Some(false));
        }
        let frame = !matches!(active_key, Some(ViewportPreviewKey::Skeleton { asset_id, object_sha256, .. })
            if *asset_id == view.asset_id && *object_sha256 == view.object_sha256);
        renderer.reload_world(&empty_viewport_preview_world("skeleton").world)?;
        renderer.show_skeleton_pose(pose, mode, selected, frame);
        *active_key = Some(key);
        return Ok(Some(true));
    }
    Ok(None)
}
