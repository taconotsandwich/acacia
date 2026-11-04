//! The IK authoring surface: rows, edits, issues and the solved preview, each
//! driven through the same document a compile reads.

use std::collections::BTreeMap;

use acacia_graph::{GraphNode, GraphValue, VariableId};
use glam::{Mat4, Quat, Vec3};

use crate::graph::authoring::schema::node_kind;
use crate::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, IkEdit, IkRowKind, ik_edit, ik_issues, ik_rows,
    ik_skeleton, ik_solve, is_ik_node,
};
use crate::skeleton::{BoneTransform, Skeleton};

use super::builders::*;
use super::nodes_basic::asset;

const ROOT: usize = 0;
const MID: usize = 1;
const TIP: usize = 2;

/// root -> mid -> tip straight up, one unit each, and `side` beside `mid`.
fn skeleton() -> Skeleton {
    let bone = |y: f32| BoneTransform {
        translation: Vec3::new(0.0, y, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    Skeleton::new(
        vec!["root".into(), "mid".into(), "tip".into(), "side".into()],
        vec![-1, 0, 1, 0],
        vec![bone(0.0), bone(1.0), bone(1.0), bone(0.5)],
        vec![Mat4::IDENTITY; 4],
    )
}

fn model_position(skeleton: &Skeleton, pose: &[BoneTransform], bone: usize) -> Vec3 {
    let mut matrices: Vec<Mat4> = Vec::with_capacity(pose.len());
    for (index, transform) in pose.iter().enumerate() {
        let parent = skeleton.parent_indices[index];
        let local = transform.to_mat4();
        matrices.push(if parent < 0 {
            local
        } else {
            matrices[parent as usize] * local
        });
    }
    matrices[bone].col(3).truncate()
}

fn node(kind: &str) -> GraphNode {
    node_kind(kind)
        .expect("catalogued kind")
        .instantiate([0.0, 0.0], None)
        .expect("top level kind")
}

fn apply(node: &mut GraphNode, edit: IkEdit<'_>) {
    let change = ik_edit(node, edit).expect("edit applies");
    match change.value {
        Some(value) => node.properties.insert(change.property, value),
        None => node.properties.remove(&change.property),
    };
}

fn set(node: &mut GraphNode, path: &str, value: &str) {
    apply(node, IkEdit::Set { path, value });
}

fn add(node: &mut GraphNode, path: &str) {
    apply(node, IkEdit::Add { path });
}

fn value_of(node: &GraphNode, path: &str) -> String {
    ik_rows(node)
        .into_iter()
        .find(|row| row.path == path)
        .unwrap_or_else(|| panic!("no row at {path}"))
        .value
}

struct Vars {
    builder: GraphBuilder,
    target: VariableId,
    pole: VariableId,
    weight: VariableId,
}

fn variables() -> Vars {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let target = builder.variable(
        "target",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([1.0, 1.0, 0.0])),
    );
    let pole = builder.variable(
        "pole",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 1.0, 2.0])),
    );
    let weight = builder.variable("weight", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    Vars {
        builder,
        target,
        pole,
        weight,
    }
}

fn two_bone(vars: &Vars) -> GraphNode {
    let mut node = node(Keys::NODE_IK_TWO_BONE);
    set(&mut node, Keys::PROPERTY_ROOT_BONE, "0");
    set(&mut node, Keys::PROPERTY_MID_BONE, "1");
    set(&mut node, Keys::PROPERTY_TIP_BONE, "2");
    set(
        &mut node,
        Keys::PROPERTY_TARGET_PARAM,
        &vars.target.to_string(),
    );
    set(&mut node, Keys::PROPERTY_POLE_PARAM, &vars.pole.to_string());
    set(
        &mut node,
        Keys::PROPERTY_BLEND_WEIGHT,
        &vars.weight.to_string(),
    );
    node
}

fn messages(vars: &Vars, node: &GraphNode) -> Vec<String> {
    ik_issues(&vars.builder.graph, node, Some(&skeleton()))
        .into_iter()
        .map(|issue| issue.message)
        .collect()
}

fn assert_issue(vars: &Vars, node: &GraphNode, expected: &str) {
    let found = messages(vars, node);
    assert!(
        found.iter().any(|message| message.contains(expected)),
        "{expected:?} not in {found:?}"
    );
}

#[test]
fn only_the_inverse_kinematics_kinds_have_rows() {
    for kind in [
        Keys::NODE_IK_TWO_BONE,
        Keys::NODE_IK_CHAIN,
        Keys::NODE_LOOK_AT,
        Keys::NODE_FOOT_PLACEMENT,
        Keys::NODE_FULL_BODY_IK,
    ] {
        let node = node(kind);
        assert!(is_ik_node(&node), "{kind}");
        assert!(!ik_rows(&node).is_empty(), "{kind}");
    }
    let rest = node(Keys::NODE_REST_POSE);
    assert!(!is_ik_node(&rest));
    assert!(ik_rows(&rest).is_empty());
}

#[test]
fn rows_read_the_defaults_lowering_assumes() {
    let chain = node(Keys::NODE_IK_CHAIN);
    assert_eq!(value_of(&chain, Keys::PROPERTY_SOLVER), "FABRIK");
    assert_eq!(value_of(&chain, Keys::PROPERTY_MAX_ITERATIONS), "10");
    assert_eq!(
        value_of(&chain, Keys::PROPERTY_CONVERGENCE_THRESHOLD),
        "0.001"
    );
    assert_eq!(value_of(&chain, Keys::PROPERTY_POLE_PARAM), "");
    let pole = ik_rows(&chain)
        .into_iter()
        .find(|row| row.path == Keys::PROPERTY_POLE_PARAM)
        .expect("pole row");
    assert_eq!(
        pole.kind,
        IkRowKind::Variable {
            data_type: Keys::TYPE_VEC3,
            required: false
        }
    );
    // A bare property falls back the same way an instantiated one starts.
    let mut bare = chain.clone();
    bare.properties.clear();
    assert_eq!(value_of(&bare, Keys::PROPERTY_SOLVER), "FABRIK");
    assert_eq!(value_of(&bare, Keys::PROPERTY_MAX_ITERATIONS), "10");
}

#[test]
fn an_edit_refuses_what_its_field_cannot_hold() {
    let mut chain = node(Keys::NODE_IK_CHAIN);
    let solver = Keys::PROPERTY_SOLVER;
    let refused = |node: &GraphNode, path, value| {
        ik_edit(node, IkEdit::Set { path, value }).expect_err(value)
    };
    assert!(refused(&chain, solver, "Newton").contains("FABRIK"));
    assert!(refused(&chain, Keys::PROPERTY_SOFT_REACH, "fast").contains("number"));
    assert!(refused(&chain, Keys::PROPERTY_SOFT_REACH, "NaN").contains("number"));
    assert!(refused(&chain, Keys::PROPERTY_MAX_ITERATIONS, "300").contains("255"));
    assert!(refused(&chain, Keys::PROPERTY_TARGET_PARAM, "x").contains("variable"));
    assert!(refused(&chain, "acacia.animation3d.property.nope", "1").contains("no longer"));
    set(&mut chain, solver, "CCD");
    assert_eq!(value_of(&chain, solver), "CCD");
    // Clearing a value goes back to the default lowering assumes.
    set(&mut chain, solver, "");
    assert_eq!(value_of(&chain, solver), "FABRIK");
}

#[test]
fn a_list_grows_and_shrinks_and_refuses_a_stale_index() {
    let mut chain = node(Keys::NODE_IK_CHAIN);
    let path = Keys::PROPERTY_BONE_CHAIN;
    add(&mut chain, path);
    add(&mut chain, path);
    add(&mut chain, path);
    assert_eq!(value_of(&chain, &format!("{path}/2")), "2");
    set(&mut chain, &format!("{path}/1"), "3");
    apply(
        &mut chain,
        IkEdit::Remove {
            path: &format!("{path}/0"),
        },
    );
    assert_eq!(value_of(&chain, &format!("{path}/0")), "3");
    assert_eq!(value_of(&chain, &format!("{path}/1")), "2");
    let stale = format!("{path}/7");
    assert!(ik_edit(&chain, IkEdit::Remove { path: &stale }).is_err());
    assert!(
        ik_edit(
            &chain,
            IkEdit::Set {
                path: &stale,
                value: "1"
            }
        )
        .is_err()
    );
    // A field that is not a list has nothing to add to.
    assert!(
        ik_edit(
            &chain,
            IkEdit::Add {
                path: Keys::PROPERTY_SOLVER
            }
        )
        .is_err()
    );
}

#[test]
fn a_two_bone_node_reaches_its_target_and_a_preview_target_overrides_it() {
    let vars = variables();
    let node = two_bone(&vars);
    let skeleton = skeleton();
    assert_eq!(messages(&vars, &node), Vec::<String>::new());

    let solved = ik_solve(&vars.builder.graph, &node, &skeleton, &BTreeMap::new()).expect("solve");
    let tip = model_position(&skeleton, &solved.pose, TIP);
    assert!((tip - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-3, "{tip}");
    assert_eq!(solved.bones, vec![ROOT, MID, TIP]);
    let handles: Vec<_> = solved.handles.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(handles, ["target", "pole"]);
    assert_eq!(solved.handles[0].position, [1.0, 1.0, 0.0]);

    let targets = BTreeMap::from([(vars.target, [-1.0, 1.0, 0.0])]);
    let moved = ik_solve(&vars.builder.graph, &node, &skeleton, &targets).expect("solve");
    let tip = model_position(&skeleton, &moved.pose, TIP);
    assert!((tip - Vec3::new(-1.0, 1.0, 0.0)).length() < 1e-3, "{tip}");
    assert_eq!(moved.handles[0].position, [-1.0, 1.0, 0.0]);
}

#[test]
fn a_chain_authored_through_edits_solves_with_either_solver() {
    let vars = variables();
    let skeleton = skeleton();
    let mut chain = node(Keys::NODE_IK_CHAIN);
    for _ in 0..3 {
        add(&mut chain, Keys::PROPERTY_BONE_CHAIN);
    }
    set(
        &mut chain,
        Keys::PROPERTY_TARGET_PARAM,
        &vars.target.to_string(),
    );
    set(
        &mut chain,
        Keys::PROPERTY_BLEND_WEIGHT,
        &vars.weight.to_string(),
    );
    assert_eq!(messages(&vars, &chain), Vec::<String>::new());
    for solver in ["FABRIK", "CCD"] {
        set(&mut chain, Keys::PROPERTY_SOLVER, solver);
        let solved = ik_solve(&vars.builder.graph, &chain, &skeleton, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{solver}: {error}"));
        let tip = model_position(&skeleton, &solved.pose, TIP);
        assert!(
            (tip - Vec3::new(1.0, 1.0, 0.0)).length() < 0.02,
            "{solver}: {tip}"
        );
    }
}

#[test]
fn a_look_at_arrives_in_one_solve_and_an_invalid_one_says_why() {
    let vars = variables();
    let skeleton = skeleton();
    let mut look = node(Keys::NODE_LOOK_AT);
    add(&mut look, Keys::PROPERTY_BONE_CHAIN);
    set(&mut look, &format!("{}/0", Keys::PROPERTY_BONE_CHAIN), "1");
    set(
        &mut look,
        Keys::PROPERTY_TARGET_PARAM,
        &vars.target.to_string(),
    );
    assert_eq!(messages(&vars, &look), Vec::<String>::new());
    let solved = ik_solve(&vars.builder.graph, &look, &skeleton, &BTreeMap::new()).expect("solve");
    assert!(solved.pose[MID].rotation.angle_between(Quat::IDENTITY) > 0.1);

    set(&mut look, Keys::PROPERTY_SPEED, "0");
    assert_issue(&vars, &look, "Speed must be above 0");
    set(&mut look, Keys::PROPERTY_CLAMP_VERTICAL, "-1");
    assert_issue(&vars, &look, "Vertical Clamp must be at least 0");
    add(&mut look, Keys::PROPERTY_CHAIN_WEIGHTS);
    add(&mut look, Keys::PROPERTY_CHAIN_WEIGHTS);
    assert_issue(&vars, &look, "2 weights for 1 bones");
    set(
        &mut look,
        &format!("{}/1", Keys::PROPERTY_CHAIN_WEIGHTS),
        "2",
    );
    assert_issue(&vars, &look, "Weight 2 must be from 0 to 1");
}

#[test]
fn foot_placement_authors_without_a_world_and_leaves_the_rest_pose() {
    let vars = variables();
    let skeleton = skeleton();
    let mut foot = node(Keys::NODE_FOOT_PLACEMENT);
    assert_issue(&vars, &foot, "Left Foot Bone needs a bone");
    assert_issue(&vars, &foot, "Right Leg Chain Tip needs a bone");
    for (side_foot, side_chain) in [
        (Keys::PROPERTY_LEFT_FOOT_BONE, Keys::PROPERTY_LEFT_IK_CHAIN),
        (
            Keys::PROPERTY_RIGHT_FOOT_BONE,
            Keys::PROPERTY_RIGHT_IK_CHAIN,
        ),
    ] {
        set(&mut foot, side_foot, "2");
        // Choosing one bone of a leg holds the others' place.
        set(&mut foot, &format!("{side_chain}/2"), "2");
        assert_eq!(value_of(&foot, &format!("{side_chain}/0")), "0");
        set(&mut foot, &format!("{side_chain}/1"), "1");
    }
    set(&mut foot, Keys::PROPERTY_HIP_BONE, "0");
    assert_eq!(messages(&vars, &foot), Vec::<String>::new());

    let solved = ik_solve(&vars.builder.graph, &foot, &skeleton, &BTreeMap::new()).expect("solve");
    assert_eq!(solved.pose, skeleton.rest_pose);

    set(&mut foot, Keys::PROPERTY_LEFT_FOOT_BONE, "3");
    assert_issue(&vars, &foot, "Left Foot Bone is not at the end");
    set(&mut foot, Keys::PROPERTY_HIP_BONE, "3");
    assert_issue(&vars, &foot, "Hip Bone is not above the left leg");
    set(
        &mut foot,
        &format!("{}/1", Keys::PROPERTY_RIGHT_IK_CHAIN),
        "3",
    );
    assert_issue(&vars, &foot, "'tip' does not hang below 'side'");
}

#[test]
fn full_body_records_author_what_lowering_reads() {
    let vars = variables();
    let skeleton = skeleton();
    let mut body = node(Keys::NODE_FULL_BODY_IK);
    assert_issue(&vars, &body, "at least one effector");
    let effectors = Keys::PROPERTY_EFFECTORS;
    add(&mut body, effectors);
    let effector = format!("{effectors}/0");
    assert_issue(&vars, &body, "Effector 1 Position Target needs a variable");
    set(&mut body, &format!("{effector}/bone_index"), "2");
    let target = vars.target.to_string();
    set(
        &mut body,
        &format!("{effector}/target_position_param"),
        &target,
    );
    set(
        &mut body,
        &format!("{effector}/target_rotation_param"),
        &vars.pole.to_string(),
    );

    let settings = Keys::PROPERTY_BONE_SETTINGS;
    add(&mut body, settings);
    let z_limit = format!("{settings}/0/z_limit");
    assert_eq!(value_of(&body, &z_limit), "free");
    set(&mut body, &z_limit, "limited");
    assert_eq!(value_of(&body, &format!("{z_limit}/min")), "-45");
    assert_eq!(value_of(&body, &format!("{z_limit}/max")), "45");
    set(
        &mut body,
        &format!("{settings}/0/preferred_angles"),
        "1, 2, 3",
    );
    assert_eq!(
        value_of(&body, &format!("{settings}/0/preferred_angles")),
        "1, 2, 3"
    );
    set(
        &mut body,
        &format!("{settings}/0/use_preferred_angles"),
        "true",
    );
    assert_eq!(
        value_of(&body, &format!("{settings}/0/use_preferred_angles")),
        "true"
    );
    set(&mut body, Keys::PROPERTY_ROOT_BEHAVIOR, "Pinned");
    assert_eq!(messages(&vars, &body), Vec::<String>::new());

    let solved = ik_solve(&vars.builder.graph, &body, &skeleton, &BTreeMap::new()).expect("solve");
    let tip = model_position(&skeleton, &solved.pose, TIP);
    assert!(tip != Vec3::new(0.0, 2.0, 0.0), "{tip}");
    // An orientation is not a place: only the position target gets a handle.
    let handles: Vec<_> = solved.handles.iter().map(|h| h.variable).collect();
    assert_eq!(handles, [vars.target]);

    set(&mut body, &format!("{z_limit}/min"), "10");
    set(&mut body, &format!("{z_limit}/max"), "5");
    assert_issue(
        &vars,
        &body,
        "Bone Setting 1 Z Limit minimum 10 is above its maximum 5",
    );
    let error =
        ik_solve(&vars.builder.graph, &body, &skeleton, &BTreeMap::new()).expect_err("bad limit");
    assert!(error.contains("greater than max"), "{error}");
    // Freeing the axis drops the limit, as an absent field means.
    set(&mut body, &z_limit, "free");
    assert_eq!(value_of(&body, &z_limit), "free");
    assert!(
        ik_rows(&body)
            .iter()
            .all(|row| row.path != format!("{z_limit}/min"))
    );

    set(&mut body, &format!("{effector}/strength"), "2");
    assert_issue(&vars, &body, "Effector 1 Strength must be from 0 to 1");
    set(&mut body, &format!("{effector}/chain_depth"), "0");
    assert_issue(&vars, &body, "Effector 1 Chain Depth must be at least 1");
    add(&mut body, effectors);
    set(&mut body, &format!("{effectors}/1/bone_index"), "2");
    assert_issue(&vars, &body, "Effector 2 repeats bone 2");
    set(&mut body, Keys::PROPERTY_OVER_RELAXATION, "3");
    assert_issue(&vars, &body, "Over Relaxation must be from 0 to 2");
}

#[test]
fn issues_name_what_the_skeleton_rules_out() {
    let vars = variables();
    let mut node = two_bone(&vars);

    set(&mut node, Keys::PROPERTY_TIP_BONE, "9");
    assert_issue(&vars, &node, "names bone 9, but the skeleton has 4 bones");
    set(&mut node, Keys::PROPERTY_TIP_BONE, "3");
    assert_issue(&vars, &node, "'side' does not hang below 'mid'");
    set(&mut node, Keys::PROPERTY_TIP_BONE, "1");
    assert_issue(&vars, &node, "names bone 1 twice");
    set(&mut node, Keys::PROPERTY_TIP_BONE, "");
    assert_issue(&vars, &node, "Tip Bone needs a bone");
    set(&mut node, Keys::PROPERTY_TIP_BONE, "2");
    assert_eq!(messages(&vars, &node), Vec::<String>::new());

    // The rules that need no bones hold without a loaded skeleton.
    set(&mut node, Keys::PROPERTY_TIP_BONE, "9");
    set(&mut node, Keys::PROPERTY_TARGET_PARAM, "");
    let unloaded = ik_issues(&vars.builder.graph, &node, None);
    assert_eq!(unloaded.len(), 1, "{unloaded:?}");
    assert_eq!(unloaded[0].path, Keys::PROPERTY_TARGET_PARAM);

    set(&mut node, Keys::PROPERTY_TIP_BONE, "2");
    set(
        &mut node,
        Keys::PROPERTY_TARGET_PARAM,
        &vars.weight.to_string(),
    );
    assert_issue(
        &vars,
        &node,
        "Target needs a vector variable, but 'weight' is not one",
    );
    set(
        &mut node,
        Keys::PROPERTY_TARGET_PARAM,
        &VariableId::new().to_string(),
    );
    assert_issue(
        &vars,
        &node,
        "Target names a variable that no longer exists",
    );
}

#[test]
fn a_weight_and_a_missing_skeleton_show_at_their_own_rows() {
    let mut vars = variables();
    let node = two_bone(&vars);
    vars.builder.graph.variables[2].default_value = Some(GraphValue::F64(1.5));
    let issues = ik_issues(&vars.builder.graph, &node, Some(&skeleton()));
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].path, Keys::PROPERTY_BLEND_WEIGHT);

    assert_eq!(ik_skeleton(&vars.builder.graph), Some(asset("skeleton")));
    vars.builder.graph.settings.clear();
    vars.builder.graph.variables[2].default_value = Some(GraphValue::F64(1.0));
    assert_eq!(ik_skeleton(&vars.builder.graph), None);
    let issues = ik_issues(&vars.builder.graph, &node, None);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].path, Keys::PROPERTY_SKELETON);
    assert!(ik_solve(&vars.builder.graph, &node, &skeleton(), &BTreeMap::new()).is_err());
}

#[test]
fn a_chain_needs_two_bones_in_order_and_a_sane_solver() {
    let vars = variables();
    let mut chain = node(Keys::NODE_IK_CHAIN);
    assert_issue(&vars, &chain, "at least two bones");
    add(&mut chain, Keys::PROPERTY_BONE_CHAIN);
    add(&mut chain, Keys::PROPERTY_BONE_CHAIN);
    set(&mut chain, &format!("{}/1", Keys::PROPERTY_BONE_CHAIN), "2");
    set(&mut chain, &format!("{}/0", Keys::PROPERTY_BONE_CHAIN), "3");
    assert_issue(&vars, &chain, "'tip' does not hang below 'side'");
    set(&mut chain, Keys::PROPERTY_MAX_ITERATIONS, "0");
    assert_issue(&vars, &chain, "Maximum Iterations must be at least 1");
    set(&mut chain, Keys::PROPERTY_CONVERGENCE_THRESHOLD, "0");
    assert_issue(&vars, &chain, "Convergence Threshold must be above 0");
    set(&mut chain, Keys::PROPERTY_SOFT_REACH, "1.5");
    assert_issue(&vars, &chain, "Soft Reach Fraction must be from 0 to 1");
    // A solver string from a hand-edited source is reported, not lost.
    chain.properties.insert(
        key(Keys::PROPERTY_SOLVER),
        GraphValue::String("Newton".to_owned()),
    );
    assert_issue(&vars, &chain, "Solver is 'Newton'");
}
