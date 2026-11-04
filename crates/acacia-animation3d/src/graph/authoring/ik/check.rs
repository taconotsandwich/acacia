//! What makes an inverse kinematics configuration invalid. Lowering knows the
//! shape of a node but not its skeleton, and the solvers skip what they cannot
//! use without a word, so a wrong bone would otherwise only show as a pose that
//! does not move.

use acacia_graph::{GraphDocument, GraphNode, GraphValue, VariableId};

use super::super::document::skeleton_id;
use super::super::keys::AnimationGraphDescriptorKeys as Keys;
use super::super::values::property;
use super::form::{IkRow, IkRowKind, ik_rows};
use crate::skeleton::Skeleton;

/// One thing wrong with a node, at the row it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IkIssue {
    /// The row's path; the skeleton setting's key for a missing skeleton.
    pub path: String,
    pub message: String,
}

struct Issues {
    list: Vec<IkIssue>,
}

impl Issues {
    fn push(&mut self, path: &str, message: impl Into<String>) {
        self.list.push(IkIssue {
            path: path.to_owned(),
            message: message.into(),
        });
    }
}

/// Everything wrong with `node` in `document`. `skeleton` is the graph's loaded
/// skeleton, without which only the rules that need no bones are checked.
pub fn ik_issues(
    document: &GraphDocument,
    node: &GraphNode,
    skeleton: Option<&Skeleton>,
) -> Vec<IkIssue> {
    let mut issues = Issues { list: Vec::new() };
    if skeleton_id(document).is_err() {
        issues.push(
            Keys::PROPERTY_SKELETON,
            "Choose the skeleton this graph animates.",
        );
    }
    let rows = ik_rows(node);
    for row in &rows {
        check_row(&mut issues, document, skeleton, row);
    }
    let form = Form { rows: &rows, node };
    match node.kind.key.as_str() {
        Keys::NODE_IK_TWO_BONE => two_bone(&mut issues, &form, skeleton),
        Keys::NODE_IK_CHAIN => chain(&mut issues, &form, skeleton),
        Keys::NODE_LOOK_AT => look_at(&mut issues, &form, skeleton),
        Keys::NODE_FOOT_PLACEMENT => foot_placement(&mut issues, &form, skeleton),
        Keys::NODE_FULL_BODY_IK => full_body(&mut issues, &form),
        _ => {}
    }
    weight(&mut issues, document, node);
    issues.list
}

fn check_row(
    issues: &mut Issues,
    document: &GraphDocument,
    skeleton: Option<&Skeleton>,
    row: &IkRow,
) {
    match row.kind {
        IkRowKind::Bone => match row.value.parse::<usize>() {
            Err(_) => issues.push(&row.path, format!("{} needs a bone.", row.title)),
            Ok(bone) => {
                if let Some(skeleton) =
                    skeleton.filter(|skeleton| bone >= skeleton.bone_names.len())
                {
                    issues.push(
                        &row.path,
                        format!(
                            "{} names bone {bone}, but the skeleton has {} bones.",
                            row.title,
                            skeleton.bone_names.len()
                        ),
                    );
                }
            }
        },
        IkRowKind::Variable {
            data_type,
            required,
        } => {
            if row.value.is_empty() {
                if required {
                    issues.push(&row.path, format!("{} needs a variable.", row.title));
                }
                return;
            }
            let variable = row
                .value
                .parse::<VariableId>()
                .ok()
                .and_then(|id| document.variables.iter().find(|item| item.id == id));
            match variable {
                None => issues.push(
                    &row.path,
                    format!("{} names a variable that no longer exists.", row.title),
                ),
                Some(variable) if variable.data_type.key.as_str() != data_type => issues.push(
                    &row.path,
                    format!(
                        "{} needs a {} variable, but '{}' is not one.",
                        row.title,
                        if data_type == Keys::TYPE_VEC3 {
                            "vector"
                        } else {
                            "float"
                        },
                        variable.name
                    ),
                ),
                Some(_) => {}
            }
        }
        IkRowKind::Choice(choices) if !choices.contains(&row.value.as_str()) => issues.push(
            &row.path,
            format!(
                "{} is '{}'; expected one of {}.",
                row.title,
                row.value,
                choices.join(", ")
            ),
        ),
        _ => {}
    }
}

/// A weight the solver would clamp is a mistake to show, not to fix silently.
fn weight(issues: &mut Issues, document: &GraphDocument, node: &GraphNode) {
    let Some(GraphValue::Variable(id)) = property(node, Keys::PROPERTY_BLEND_WEIGHT) else {
        return;
    };
    let default = document
        .variables
        .iter()
        .find(|variable| variable.id == *id)
        .and_then(|variable| variable.default_value.as_ref());
    if let Some(GraphValue::F64(value)) = default
        && !(0.0..=1.0).contains(value)
    {
        issues.push(
            Keys::PROPERTY_BLEND_WEIGHT,
            format!("Weight starts at {value}; the solver only takes 0 to 1."),
        );
    }
}

/// A node's rows, read back by path.
struct Form<'a> {
    rows: &'a [IkRow],
    node: &'a GraphNode,
}

impl Form<'_> {
    fn row(&self, path: &str) -> Option<&IkRow> {
        self.rows.iter().find(|row| row.path == path)
    }

    fn bone(&self, path: &str) -> Option<usize> {
        self.row(path)?.value.parse().ok()
    }

    fn number(&self, path: &str) -> Option<f64> {
        self.row(path)?.value.parse().ok()
    }

    /// The rows directly under the list at `path`, with their index.
    fn items(&self, path: &str) -> Vec<&IkRow> {
        let prefix = format!("{path}/");
        self.rows
            .iter()
            .filter(|row| {
                row.path
                    .strip_prefix(&prefix)
                    .is_some_and(|rest| !rest.contains('/'))
            })
            .collect()
    }

    fn bones(&self, path: &str) -> Vec<usize> {
        self.items(path)
            .iter()
            .filter_map(|row| row.value.parse().ok())
            .collect()
    }

    fn list_len(&self, path: &str) -> usize {
        match property(self.node, path) {
            Some(GraphValue::List(list)) => list.values.len(),
            _ => 0,
        }
    }
}

/// Whether `bone` hangs below `ancestor`.
fn is_below(skeleton: &Skeleton, bone: usize, ancestor: usize) -> bool {
    let mut current = bone;
    while let Some(&parent) = skeleton.parent_indices.get(current) {
        let Ok(parent) = usize::try_from(parent) else {
            return false;
        };
        if parent == ancestor {
            return true;
        }
        current = parent;
    }
    false
}

/// Every solver keeps a chain's lengths by rotating each bone about its parent,
/// which only holds for bones ordered down one branch of the skeleton.
fn descends(
    issues: &mut Issues,
    skeleton: Option<&Skeleton>,
    path: &str,
    label: &str,
    bones: &[usize],
) {
    for (index, bone) in bones.iter().enumerate() {
        if bones[..index].contains(bone) {
            issues.push(path, format!("{label} names bone {bone} twice."));
            return;
        }
    }
    let Some(skeleton) = skeleton else {
        return;
    };
    let name = |bone: usize| skeleton.bone_names.get(bone).map(String::as_str);
    for pair in bones.windows(2) {
        let (Some(upper), Some(lower)) = (name(pair[0]), name(pair[1])) else {
            continue;
        };
        if !is_below(skeleton, pair[1], pair[0]) {
            issues.push(
                path,
                format!("{label}: '{lower}' does not hang below '{upper}'."),
            );
        }
    }
}

fn at_least(issues: &mut Issues, form: &Form<'_>, path: &str, label: &str, minimum: f64) {
    if form.number(path).is_some_and(|value| value < minimum) {
        issues.push(path, format!("{label} must be at least {minimum}."));
    }
}

fn above_zero(issues: &mut Issues, form: &Form<'_>, path: &str, label: &str) {
    if form.number(path).is_some_and(|value| value <= 0.0) {
        issues.push(path, format!("{label} must be above 0."));
    }
}

fn unit(issues: &mut Issues, form: &Form<'_>, path: &str, label: &str) {
    if form
        .number(path)
        .is_some_and(|value| !(0.0..=1.0).contains(&value))
    {
        issues.push(path, format!("{label} must be from 0 to 1."));
    }
}

fn two_bone(issues: &mut Issues, form: &Form<'_>, skeleton: Option<&Skeleton>) {
    let bones: Vec<usize> = [
        Keys::PROPERTY_ROOT_BONE,
        Keys::PROPERTY_MID_BONE,
        Keys::PROPERTY_TIP_BONE,
    ]
    .iter()
    .filter_map(|path| form.bone(path))
    .collect();
    if bones.len() == 3 {
        descends(
            issues,
            skeleton,
            Keys::PROPERTY_MID_BONE,
            "The two-bone chain",
            &bones,
        );
    }
}

fn chain(issues: &mut Issues, form: &Form<'_>, skeleton: Option<&Skeleton>) {
    let path = Keys::PROPERTY_BONE_CHAIN;
    if form.list_len(path) < 2 {
        issues.push(path, "Bone Chain needs at least two bones.");
    }
    descends(issues, skeleton, path, "Bone Chain", &form.bones(path));
    at_least(
        issues,
        form,
        Keys::PROPERTY_MAX_ITERATIONS,
        "Maximum Iterations",
        1.0,
    );
    above_zero(
        issues,
        form,
        Keys::PROPERTY_CONVERGENCE_THRESHOLD,
        "Convergence Threshold",
    );
    unit(
        issues,
        form,
        Keys::PROPERTY_SOFT_REACH,
        "Soft Reach Fraction",
    );
}

fn look_at(issues: &mut Issues, form: &Form<'_>, skeleton: Option<&Skeleton>) {
    let path = Keys::PROPERTY_BONE_CHAIN;
    let count = form.list_len(path);
    if count == 0 {
        issues.push(path, "Bone Chain needs at least one bone.");
    }
    descends(issues, skeleton, path, "Bone Chain", &form.bones(path));
    let weights = form.list_len(Keys::PROPERTY_CHAIN_WEIGHTS);
    if weights != 0 && weights != count {
        issues.push(
            Keys::PROPERTY_CHAIN_WEIGHTS,
            format!("Chain Weights has {weights} weights for {count} bones."),
        );
    }
    for row in form.items(Keys::PROPERTY_CHAIN_WEIGHTS) {
        unit(issues, form, &row.path, &row.title);
    }
    for (path, label) in [
        (Keys::PROPERTY_CLAMP_HORIZONTAL, "Horizontal Clamp"),
        (Keys::PROPERTY_CLAMP_VERTICAL, "Vertical Clamp"),
    ] {
        at_least(issues, form, path, label, 0.0);
    }
    // A response rate of zero never leaves the pose it started from.
    above_zero(issues, form, Keys::PROPERTY_SPEED, "Speed");
}

fn foot_placement(issues: &mut Issues, form: &Form<'_>, skeleton: Option<&Skeleton>) {
    let hip = form.bone(Keys::PROPERTY_HIP_BONE);
    for (foot_path, chain_path, side) in [
        (
            Keys::PROPERTY_LEFT_FOOT_BONE,
            Keys::PROPERTY_LEFT_IK_CHAIN,
            "Left",
        ),
        (
            Keys::PROPERTY_RIGHT_FOOT_BONE,
            Keys::PROPERTY_RIGHT_IK_CHAIN,
            "Right",
        ),
    ] {
        // An unset bone has its own row to speak for it.
        let count = form.list_len(chain_path);
        if count > 3 {
            issues.push(
                chain_path,
                format!("{side} Leg Chain has {count} bones; a leg takes three."),
            );
        }
        if count != 3 {
            continue;
        }
        let bones = form.bones(chain_path);
        let label = format!("{side} Leg Chain");
        descends(issues, skeleton, chain_path, &label, &bones);
        let Some(skeleton) = skeleton else {
            continue;
        };
        // The foot only follows the leg from the end of the chain on.
        if let (Some(foot), Some(&tip)) = (form.bone(foot_path), bones.last())
            && foot != tip
            && !is_below(skeleton, foot, tip)
        {
            issues.push(
                foot_path,
                format!("{side} Foot Bone is not at the end of its leg chain."),
            );
        }
        // Lowered hips carry the legs only if the legs hang from them.
        if let (Some(hip), Some(&root)) = (hip, bones.first())
            && hip != root
            && !is_below(skeleton, root, hip)
        {
            issues.push(
                Keys::PROPERTY_HIP_BONE,
                format!("Hip Bone is not above the {} leg.", side.to_lowercase()),
            );
        }
    }
    above_zero(
        issues,
        form,
        Keys::PROPERTY_RAYCAST_DISTANCE,
        "Raycast Distance",
    );
    at_least(
        issues,
        form,
        Keys::PROPERTY_RAYCAST_HEIGHT,
        "Raycast Height",
        0.0,
    );
    at_least(
        issues,
        form,
        Keys::PROPERTY_HIP_ADJUSTMENT_SPEED,
        "Hip Adjustment Speed",
        0.0,
    );
    above_zero(
        issues,
        form,
        Keys::PROPERTY_MAX_CORRECTION,
        "Maximum Correction",
    );
}

fn full_body(issues: &mut Issues, form: &Form<'_>) {
    let effectors = Keys::PROPERTY_EFFECTORS;
    let count = form.list_len(effectors);
    if count == 0 {
        issues.push(effectors, "Effectors needs at least one effector.");
    }
    let mut bones = Vec::new();
    for index in 0..count {
        let path = format!("{effectors}/{index}");
        if let Some(bone) = form.bone(&format!("{path}/bone_index")) {
            if bones.contains(&bone) {
                issues.push(
                    &path,
                    format!("Effector {} repeats bone {bone}.", index + 1),
                );
            }
            bones.push(bone);
        }
        for (field, label) in [
            ("position_alpha", "Position Alpha"),
            ("rotation_alpha", "Rotation Alpha"),
            ("strength", "Strength"),
        ] {
            unit(
                issues,
                form,
                &format!("{path}/{field}"),
                &format!("Effector {} {label}", index + 1),
            );
        }
        at_least(
            issues,
            form,
            &format!("{path}/chain_depth"),
            &format!("Effector {} Chain Depth", index + 1),
            1.0,
        );
    }
    let settings = Keys::PROPERTY_BONE_SETTINGS;
    let mut bones = Vec::new();
    for index in 0..form.list_len(settings) {
        let path = format!("{settings}/{index}");
        let title = format!("Bone Setting {}", index + 1);
        if let Some(bone) = form.bone(&format!("{path}/bone_index")) {
            if bones.contains(&bone) {
                issues.push(&path, format!("{title} repeats bone {bone}."));
            }
            bones.push(bone);
        }
        for (field, label) in [
            ("rotation_stiffness", "Rotation Stiffness"),
            ("position_stiffness", "Position Stiffness"),
        ] {
            unit(
                issues,
                form,
                &format!("{path}/{field}"),
                &format!("{title} {label}"),
            );
        }
        for axis in ["x_limit", "y_limit", "z_limit"] {
            let limit = format!("{path}/{axis}");
            if let (Some(min), Some(max)) = (
                form.number(&format!("{limit}/min")),
                form.number(&format!("{limit}/max")),
            ) && min > max
            {
                issues.push(
                    &limit,
                    format!(
                        "{title} {} Limit minimum {min} is above its maximum {max}.",
                        axis[..1].to_uppercase()
                    ),
                );
            }
        }
    }
    at_least(issues, form, Keys::PROPERTY_ITERATIONS, "Iterations", 1.0);
    above_zero(
        issues,
        form,
        Keys::PROPERTY_MASS_MULTIPLIER,
        "Mass Multiplier",
    );
    above_zero(issues, form, Keys::PROPERTY_MAX_ANGLE, "Maximum Angle");
    let relaxation = Keys::PROPERTY_OVER_RELAXATION;
    if form
        .number(relaxation)
        .is_some_and(|value| !(0.0..=2.0).contains(&value))
    {
        issues.push(relaxation, "Over Relaxation must be from 0 to 2.");
    }
}
