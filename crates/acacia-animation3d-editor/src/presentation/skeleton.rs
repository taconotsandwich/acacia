use super::clip_preview::selected_clip_preview;
use acacia_editor::presentation::asset_structure::{AssetStructureKind, AssetStructurePanel};
use acacia_editor::presentation::assets::selected_asset;
use acacia_editor::presentation::hierarchy::HierarchyRow;
use acacia_editor::presentation::inspector::{InspectorRow, blank_inspector_row};
use acacia_editor::state::{EditorPanelSnapshot, SkeletonPoseView};
use std::collections::HashSet;

pub(crate) fn panel(snapshot: &EditorPanelSnapshot) -> Option<AssetStructurePanel> {
    if let Some(view) = snapshot.skeleton_inspection.as_ref() {
        let status = "Read-only imported skeleton.";
        return Some(pose_panel(
            snapshot,
            &view.asset_id,
            &view.asset_name,
            &view.data,
            status,
        ));
    }
    let preview = selected_clip_preview(snapshot)?;
    let name = selected_asset(snapshot).map_or("", |asset| asset.name.as_str());
    let status = "The skeleton this clip plays on.";
    Some(pose_panel(
        snapshot,
        &preview.asset_id,
        name,
        &preview.facts.skeleton,
        status,
    ))
}

fn pose_panel(
    snapshot: &EditorPanelSnapshot,
    asset_id: &str,
    name: &str,
    data: &Result<SkeletonPoseView, String>,
    status: &str,
) -> AssetStructurePanel {
    let mut panel = AssetStructurePanel {
        asset_id: asset_id.to_string(),
        name: name.to_string(),
        kind: AssetStructureKind::Package("Skeleton"),
        ..AssetStructurePanel::default()
    };
    match data {
        Ok(pose) => {
            let selection = &snapshot.presentation.structure_selection;
            let selected = (selection.asset_id == asset_id)
                .then(|| selected_bone(&selection.element_id, pose))
                .flatten();
            panel.selected_id = selected
                .map(|index| format!("bone:{index}"))
                .unwrap_or_default();
            let tree = &snapshot.presentation.asset_structure;
            panel.rows = skeleton_rows(pose, selected, &tree.collapsed, &tree.filter);
            panel.status = format!("{} bones. {status}", pose.bones.len());
        }
        Err(error) => panel.status = error.clone(),
    }
    panel
}

pub fn selected_bone(id: &str, pose: &SkeletonPoseView) -> Option<usize> {
    id.strip_prefix("bone:")
        .and_then(|index| index.parse().ok())
        .filter(|index: &usize| *index < pose.bones.len())
}

pub fn skeleton_rows(
    pose: &SkeletonPoseView,
    selected: Option<usize>,
    collapsed: &HashSet<String>,
    filter: &str,
) -> Vec<HierarchyRow> {
    let filter = filter.trim().to_lowercase();
    let mut children = vec![Vec::new(); pose.bones.len()];
    let mut roots = Vec::new();
    let mut visible = vec![filter.is_empty(); pose.bones.len()];
    for bone in &pose.bones {
        if let Some(parent) = bone.parent {
            children[parent].push(bone.index);
        } else {
            roots.push(bone.index);
        }
        if !filter.is_empty() && bone.path.join(" / ").to_lowercase().contains(&filter) {
            visible[bone.index] = true;
        }
    }
    for index in (0..pose.bones.len()).rev() {
        if visible[index]
            && let Some(parent) = pose.bones[index].parent
        {
            visible[parent] = true;
        }
    }
    let mut stack: Vec<_> = roots.into_iter().rev().map(|index| (index, 0)).collect();
    let mut rows = Vec::new();
    while let Some((index, depth)) = stack.pop() {
        if !visible[index] {
            continue;
        }
        let bone = &pose.bones[index];
        let id = format!("bone:{index}");
        let expanded = !filter.is_empty() || !collapsed.contains(&id);
        rows.push(HierarchyRow {
            id,
            name: bone.path.last().map(String::as_str).unwrap_or("").into(),
            depth,
            selected: selected == Some(index),
            index: rows.len() as i32,
            has_children: !children[index].is_empty(),
            expanded,
            active: true,
            script_count: 0,
            issue_count: 0,
            issue_tooltip: String::new(),
            icon_token: "node".into(),
        });
        if expanded {
            stack.extend(
                children[index]
                    .iter()
                    .rev()
                    .map(|child| (*child, depth + 1)),
            );
        }
    }
    rows
}

pub fn skeleton_inspector_rows(
    snapshot: &EditorPanelSnapshot,
    selection: &str,
) -> Vec<InspectorRow> {
    let Some(view) = snapshot
        .inspector_skeleton_inspection
        .as_ref()
        .filter(|view| {
            snapshot.inspector_target_type == "asset"
                && snapshot.inspector_target_id == view.asset_id
        })
    else {
        return Vec::new();
    };
    let pose = match &view.data {
        Ok(pose) => pose,
        Err(error) => return vec![detail("Skeleton", "Error", error)],
    };
    let mut rows = vec![
        detail("Skeleton", "Bones", &pose.bones.len().to_string()),
        detail("Skeleton", "Imported object", &view.object_sha256),
    ];
    let Some(index) = selected_bone(selection, pose) else {
        rows.push(detail(
            "Skeleton",
            "Selection",
            "Select a bone in Asset Structure.",
        ));
        return rows;
    };
    let bone = &pose.bones[index];
    rows.push(detail("Bone", "Index", &index.to_string()));
    rows.push(detail("Bone", "Path segments", &format!("{:?}", bone.path)));
    rows.push(detail(
        "Bone",
        "Parent",
        &bone
            .parent
            .map(|parent| parent.to_string())
            .unwrap_or_else(|| "Root".into()),
    ));
    rows.push(detail(
        "Rest local",
        "Translation",
        &format_values(&bone.rest_translation),
    ));
    rows.push(detail(
        "Rest local",
        "Rotation (xyzw)",
        &format_values(&bone.rest_rotation),
    ));
    rows.push(detail(
        "Rest local",
        "Scale",
        &format_values(&bone.rest_scale),
    ));
    for (group, matrix) in [
        ("Rest model", &bone.rest_model),
        ("Bind model", &bone.bind_model),
        ("Inverse bind", &bone.inverse_bind),
    ] {
        for row in 0..4 {
            rows.push(detail(
                group,
                &format!("Row {row}"),
                &format_values(&[
                    matrix[row],
                    matrix[4 + row],
                    matrix[8 + row],
                    matrix[12 + row],
                ]),
            ));
        }
    }
    rows
}

fn detail(group: &str, label: &str, value: &str) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = group.into();
    row.name = label.into();
    row.value = value.into();
    row
}

fn format_values(values: &[f32]) -> String {
    values
        .iter()
        .map(|value| format!("{value:.6}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
#[path = "../tests/presentation/skeleton.rs"]
mod tests;
