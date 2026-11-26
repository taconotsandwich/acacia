use crate::retarget_authoring::{
    BonePath, RetargetEditorSnapshot, UnmappedBonePolicy, chain_covers,
};
use acacia_editor::state::{EditorDiagnostic, SkeletonPoseView};

/// One thing the panel has to say about the map's bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetargetDiagnostic {
    pub id: String,
    pub message: String,
}

pub fn stamp(view: &RetargetEditorSnapshot) -> String {
    format!("{}:{}:{}", view.asset_id, view.source_sha256, view.revision)
}

pub fn path_label(path: &[String]) -> String {
    path.iter()
        .map(|segment| segment.replace('\\', "\\\\").replace('/', "\\/"))
        .collect::<Vec<_>>()
        .join("/")
}

pub fn bone_label(pose: Option<&SkeletonPoseView>, path: &[String]) -> (String, i32) {
    if path.is_empty() {
        return ("Choose bone".into(), -1);
    }
    match pose.and_then(|pose| pose.bones.iter().find(|bone| bone.path == path)) {
        Some(bone) => (
            format!("{}: {}", bone.index, path_label(path)),
            bone.index as i32,
        ),
        None => (format!("Missing: {}", path_label(path)), -1),
    }
}

/// What stopped the map's last import, and how its rows bind the skeletons as
/// they are imported now. The compile error stays the status line's; this names
/// every row it could be about.
pub fn diagnostics(
    view: &RetargetEditorSnapshot,
    project: &[EditorDiagnostic],
) -> Vec<RetargetDiagnostic> {
    let mut rows = Vec::new();
    let map = view.asset_id.to_string();
    if let Some(failure) = project
        .iter()
        .find(|diagnostic| diagnostic.asset_id() == Some(map.as_str()))
    {
        rows.push(RetargetDiagnostic {
            id: "import".into(),
            message: format!(
                "The last import stopped at this map and changed nothing: {}. A rig it binds cannot import until it compiles: make the row optional or remove it, then apply.",
                failure.message
            ),
        });
    }
    let (Some(source), Some(target)) = (&view.source_skeleton, &view.target_skeleton) else {
        return rows;
    };
    let mut slot = |id: String, pose: &SkeletonPoseView, path: &BonePath, optional: bool| {
        let label = path_label(&path.0);
        let problem = match bone_state(pose, &path.0) {
            BoneState::Bound => return,
            BoneState::Unset => "choose a bone.".to_owned(),
            BoneState::Ambiguous => format!("{label} names more than one bone."),
            BoneState::Missing if optional => format!("{label} is missing; the row is skipped."),
            BoneState::Missing => format!("{label} is missing. Choose a bone."),
        };
        rows.push(RetargetDiagnostic {
            message: format!("{id}: {problem}"),
            id,
        });
    };
    let descriptor = &view.descriptor;
    for (index, mapping) in descriptor.mappings.iter().enumerate() {
        let row = index + 1;
        let optional = mapping.optional;
        slot(
            format!("Mapping {row} source"),
            source,
            &mapping.source,
            optional,
        );
        slot(
            format!("Mapping {row} target"),
            target,
            &mapping.target,
            optional,
        );
    }
    for (index, chain) in descriptor.chains.iter().enumerate() {
        let row = index + 1;
        let ends = [
            ("source root", source, &chain.source.root),
            ("source tip", source, &chain.source.tip),
            ("target root", target, &chain.target.root),
            ("target tip", target, &chain.target.tip),
        ];
        for (end, pose, path) in ends {
            slot(format!("Chain {row} {end}"), pose, path, chain.optional);
        }
    }
    if let Some(root) = &descriptor.root_motion {
        slot("Root motion source".into(), source, &root.source, false);
        slot("Root motion target".into(), target, &root.target, false);
    }
    if descriptor.unmapped_bones == UnmappedBonePolicy::Reject {
        let unmapped: Vec<_> = target
            .bones
            .iter()
            .filter(|bone| {
                let mut mappings = descriptor.mappings.iter();
                let mut chains = descriptor.chains.iter();
                !mappings.any(|mapping| mapping.target.0 == bone.path)
                    && !chains.any(|chain| chain_covers(&chain.target, &bone.path))
            })
            .map(|bone| path_label(&bone.path))
            .collect();
        if !unmapped.is_empty() {
            rows.push(RetargetDiagnostic {
                id: "unmapped".into(),
                message: format!(
                    "Unmapped target bones ({}): {}",
                    unmapped.len(),
                    unmapped.join(", ")
                ),
            });
        }
    }
    rows
}

enum BoneState {
    Unset,
    Bound,
    Missing,
    Ambiguous,
}

/// As the map's compile walks a path: from the root, one segment at a time.
fn bone_state(pose: &SkeletonPoseView, path: &[String]) -> BoneState {
    if path.is_empty() {
        return BoneState::Unset;
    }
    for length in 1..=path.len() {
        let prefix = &path[..length];
        match pose.bones.iter().filter(|bone| bone.path == prefix).count() {
            0 => return BoneState::Missing,
            1 => {}
            _ => return BoneState::Ambiguous,
        }
    }
    BoneState::Bound
}
