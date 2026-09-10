use crate::retarget_authoring::RetargetEditorSnapshot;
use crate::state::SkeletonPoseView;

pub fn stamp(view: &RetargetEditorSnapshot) -> String {
    format!("{}:{}:{}", view.asset_id, view.source_sha256, view.revision)
}

fn bone_labels(pose: Option<&SkeletonPoseView>) -> Vec<String> {
    pose.into_iter()
        .flat_map(|pose| &pose.bones)
        .map(|bone| format!("{}: {}", bone.index, path_label(&bone.path)).into())
        .collect()
}

pub fn path_label(path: &[String]) -> String {
    path.iter()
        .map(|segment| segment.replace('\\', "\\\\").replace('/', "\\/"))
        .collect::<Vec<_>>()
        .join("/")
}

pub fn bone_label(pose: Option<&SkeletonPoseView>, path: &[String]) -> (String, i32) {
    match pose.and_then(|pose| pose.bones.iter().find(|bone| bone.path == path)) {
        Some(bone) => (
            format!("{}: {}", bone.index, path_label(path)).into(),
            bone.index as i32,
        ),
        None => (format!("Missing: {}", path_label(path)).into(), -1),
    }
}
