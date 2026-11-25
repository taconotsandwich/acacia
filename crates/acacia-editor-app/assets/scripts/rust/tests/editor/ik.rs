//! The inverse kinematics panel, driven as an animator drives it. The graph and
//! its node are selected through the session, which the graph editor's own tests
//! cover; everything after that goes through the pointer and the keyboard.

#[path = "ik/panel.rs"]
mod panel;

use super::skeletal_clip::rig;
use super::*;
use acacia_animation3d::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use acacia_animation3d_editor::ik_authoring::IkPanelView;
use acacia_graph::GraphValue;
use panel::Panel;

fn as_f64(position: [f32; 3]) -> [f64; 3] {
    position.map(f64::from)
}

fn near(found: [f32; 2], expected: [f32; 2]) -> bool {
    (found[0] - expected[0]).abs() <= 2.0 && (found[1] - expected[1]).abs() <= 2.0
}

#[test]
fn the_offer_stands_for_a_selected_ik_node_and_closing_brings_it_back() {
    let mut panel = Panel::new();
    let offer = panel.element("ik-edit");
    assert!(!panel.shown(offer));
    panel.open(panel.chain);
    assert!(panel.shown(panel.element("ik-panel")));
    assert!(!panel.shown(panel.element("ik-edit")));
    assert_eq!(panel.text("ik-title"), panel.view().title);
    assert!(!panel.view().title.is_empty());

    panel.press("ik-close");
    assert!(
        panel
            .thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<IkPanelView>()
            .is_none()
    );
    assert!(!panel.shown(panel.element("ik-panel")));
    assert!(panel.shown(panel.element("ik-edit")));
    panel.finish();
}

#[test]
fn a_chain_is_authored_from_the_panel_with_each_problem_named_until_it_solves() {
    let mut panel = Panel::new();
    panel.open(panel.chain);
    assert!(
        panel
            .issues()
            .iter()
            .any(|issue| issue.contains("skeleton")),
        "{:?}",
        panel.issues()
    );

    let skeleton = panel.skeleton();
    panel.choose_skeleton();
    let view = panel.view();
    assert_eq!(view.skeleton.unwrap().to_string(), skeleton);
    assert_eq!(view.bones.unwrap().bones.len(), 2);
    assert!(
        !panel
            .issues()
            .iter()
            .any(|issue| issue.contains("skeleton"))
    );

    let bones = Keys::PROPERTY_BONE_CHAIN;
    panel.press_row(bones, "ik-add");
    assert!(
        panel
            .issues()
            .iter()
            .any(|issue| issue.contains("two bones")),
        "{:?}",
        panel.issues()
    );
    panel.press_row(bones, "ik-add");
    let (first, second) = (format!("{bones}/0"), format!("{bones}/1"));
    assert_eq!(panel.text_of(panel.row(&first, "ik-pick")), "root");
    assert_eq!(panel.text_of(panel.row(&second, "ik-pick")), "joint");

    // The picker offers the skeleton's bones by name, and a bone twice is refused
    // by name too.
    panel.press_row(&second, "ik-pick");
    assert!(panel.option("0").is_some() && panel.option("1").is_some());
    panel.choose("0");
    assert_eq!(panel.text_of(panel.row(&second, "ik-pick")), "root");
    assert!(
        panel.issues().iter().any(|issue| issue.contains("twice")),
        "{:?}",
        panel.issues()
    );
    panel.pick(&second, "1");
    assert!(!panel.issues().iter().any(|issue| issue.contains("twice")));

    let target = Keys::PROPERTY_TARGET_PARAM;
    // Until it can solve it shows the rest pose, with nothing to drag.
    assert!(panel.view().pose.unwrap().handles.is_empty());
    assert_eq!(panel.text_of(panel.row(target, "ik-pick")), "None");
    panel.press_row(target, "ik-new-variable");
    let saved = panel.saved();
    let created = saved
        .variables
        .iter()
        .find(|variable| variable.id != panel.weight);
    let created = created.unwrap();
    assert_eq!(panel.value(target), created.id.to_string());
    assert_eq!(panel.text_of(panel.row(target, "ik-pick")), created.name);

    // A variable row offers the variables of its own type.
    let weight = Keys::PROPERTY_BLEND_WEIGHT;
    assert!(
        panel.issues().iter().any(|issue| issue.contains("Weight")),
        "{:?}",
        panel.issues()
    );
    panel.press_row(weight, "ik-pick");
    assert!(panel.option(&created.id.to_string()).is_none());
    panel.choose(&panel.weight.to_string());
    assert_eq!(panel.text_of(panel.row(weight, "ik-pick")), "weight");
    assert_eq!(panel.issues(), Vec::<String>::new());
    let view = panel.view();
    let pose = view.pose.expect("the chain solves");
    assert_eq!(pose.bones, vec![0, 1]);
    assert_eq!(pose.handles.len(), 1);
    assert_eq!(pose.handles[0].variable, created.id);
    assert_eq!(
        pose.handles[0].position,
        [0.0, 1.0, 0.0],
        "the bone it follows"
    );

    // None is on offer only where the field may stay empty.
    panel.press_row(target, "ik-pick");
    assert!(panel.option("").is_none());
    panel.choose(&created.id.to_string());
    let pole = Keys::PROPERTY_POLE_PARAM;
    panel.press_row(pole, "ik-pick");
    assert!(panel.option("").is_some());
    assert!(panel.option(&created.id.to_string()).is_some());
    assert!(panel.option(&panel.weight.to_string()).is_none());
    panel.choose(&created.id.to_string());
    assert_eq!(panel.value(pole), created.id.to_string());
    panel.pick(pole, "");
    assert_eq!(panel.value(pole), "");

    panel.pick(Keys::PROPERTY_SOLVER, "CCD");
    assert_eq!(panel.value(Keys::PROPERTY_SOLVER), "CCD");
    panel.finish();
}

#[test]
fn a_typed_value_saves_a_bad_one_is_refused_and_undo_takes_back_one_step() {
    let mut panel = Panel::new();
    panel.author_chain();
    let iterations = Keys::PROPERTY_MAX_ITERATIONS;
    let before = panel.bytes();
    panel.enter(iterations, "5");
    assert_eq!(panel.value(iterations), "5");
    assert_ne!(panel.bytes(), before);
    let accepted = panel.bytes();

    panel.enter(iterations, "300");
    assert_eq!(panel.value(iterations), "5");
    assert_eq!(panel.bytes(), accepted);

    panel.undo();
    assert_eq!(panel.value(iterations), "10");
    assert_eq!(panel.bytes(), before);

    panel.undo();
    assert_eq!(panel.value(Keys::PROPERTY_BLEND_WEIGHT), "");
    assert_eq!(panel.saved().variables.len(), 2);

    // Creating a variable and binding it were one step.
    panel.undo();
    assert_eq!(panel.value(Keys::PROPERTY_TARGET_PARAM), "");
    assert_eq!(panel.saved().variables.len(), 1);
    panel.finish();
}

/// The panel has no picker of its own because the default dock keeps the graph's
/// settings on screen beside it.
#[test]
fn the_skeleton_is_chosen_in_the_graphs_settings_beside_the_open_panel() {
    let mut panel = Panel::with_preview();
    panel.show_graph_over_panel();
    panel.open(panel.chain);
    let (row, open) = (
        panel.skeleton_row("graph-property-asset"),
        panel.element("ik-panel"),
    );
    assert!(panel.shown(row) && panel.shown(open));
    let (row, open) = (panel.rect(row), panel.rect(open));
    assert!(row[1] + row[3] <= open[1], "{row:?} {open:?}");
    assert!(
        panel
            .issues()
            .contains(&"Choose the skeleton in this graph's settings.".to_owned()),
        "{:?}",
        panel.issues()
    );
    assert_eq!(
        panel.text_of(panel.skeleton_row("graph-property-reference")),
        "None"
    );

    let skeleton = panel.skeleton();
    panel.choose_skeleton_in_row();
    assert_eq!(panel.view().skeleton.unwrap().to_string(), skeleton);
    assert!(
        panel
            .text_of(panel.skeleton_row("graph-property-reference"))
            .contains("rig")
    );
    assert!(
        !panel
            .issues()
            .iter()
            .any(|issue| issue.contains("skeleton"))
    );
    panel.finish();
}

#[test]
fn effectors_and_bone_limits_are_added_edited_and_removed_from_the_panel() {
    let mut panel = Panel::new();
    panel.open(panel.body);
    panel.choose_skeleton();
    assert!(
        panel
            .issues()
            .iter()
            .any(|issue| issue.contains("effector")),
        "{:?}",
        panel.issues()
    );
    let effectors = Keys::PROPERTY_EFFECTORS;
    panel.press_row(effectors, "ik-add");
    assert!(
        !panel
            .issues()
            .iter()
            .any(|issue| issue.contains("at least one effector"))
    );
    let effector = format!("{effectors}/0");
    assert!(panel.shown(panel.row(&effector, "ik-remove")));
    panel.pick(&format!("{effector}/bone_index"), "1");
    assert_eq!(
        panel.text_of(panel.row(&format!("{effector}/bone_index"), "ik-pick")),
        "joint"
    );
    panel.press_row(
        &format!("{effector}/target_position_param"),
        "ik-new-variable",
    );
    panel.press_row(
        &format!("{effector}/target_rotation_param"),
        "ik-new-variable",
    );
    assert_eq!(panel.issues(), Vec::<String>::new());
    let view = panel.view();
    assert_eq!(view.pose.expect("the effector solves").handles.len(), 1);

    let settings = Keys::PROPERTY_BONE_SETTINGS;
    panel.press_row(settings, "ik-add");
    let setting = format!("{settings}/0");
    let limit = format!("{setting}/x_limit");
    panel.pick(&limit, "limited");
    assert_eq!(panel.value(&limit), "limited");
    panel.enter(&format!("{setting}/x_limit/min"), "-30");
    assert_eq!(panel.value(&format!("{setting}/x_limit/min")), "-30");

    let stretch = Keys::PROPERTY_ALLOW_STRETCH;
    assert_eq!(panel.text_of(panel.row(stretch, "ik-toggle")), "Off");
    panel.press_row(stretch, "ik-toggle");
    assert_eq!(panel.text_of(panel.row(stretch, "ik-toggle")), "On");
    assert_eq!(panel.value(stretch), "true");

    panel.press_row(&setting, "ik-remove");
    assert!(panel.item("ik-rows", &setting, "ik-remove").is_none());
    panel.press_row(&effector, "ik-remove");
    assert!(panel.item("ik-rows", &effector, "ik-remove").is_none());
    assert!(panel.view().pose.unwrap().handles.is_empty());
    panel.finish();
}

#[test]
fn a_node_the_preview_cannot_solve_in_full_says_so() {
    let mut panel = Panel::new();
    panel.open(panel.chain);
    assert!(!panel.shown(panel.element("ik-limit")));
    panel.select(panel.foot);
    assert!(panel.shown(panel.element("ik-limit")));
    assert!(
        panel.text("ik-limit").contains("physics"),
        "{}",
        panel.text("ik-limit")
    );
    panel.finish();
}

#[test]
fn a_reimported_skeleton_shows_in_the_open_panel() {
    let mut panel = Panel::new();
    panel.author_chain();
    let root = panel.temp.path().join("project");
    let rest = |panel: &Panel| panel.view().bones.unwrap().bones[1].rest_model[13];
    assert_eq!(rest(&panel), 1.0);
    panel
        .thread
        .handle()
        .with_session(move |session| {
            rig::write_rig(&root.join("assets"), "rig", 2.0);
            assert!(session.import_asset("assets/rig.gltf").is_success());
        })
        .unwrap();
    run_until_idle(&mut panel.app);
    assert_eq!(rest(&panel), 2.0);
    panel.finish();
}

#[test]
fn a_target_drags_in_the_preview_and_stays_out_of_the_document_until_it_is_kept() {
    let mut panel = Panel::with_preview();
    panel.author_chain();
    panel.show_preview();
    let before = panel.bytes();
    let handle = panel.view().pose.unwrap().handles[0].clone();
    let rest = handle.position;

    let start = panel.window_point(rest);
    let end = [start[0] + 40.0, start[1] - 20.0];
    panel.drag(start, end);
    let view = panel.view();
    let moved = *view.moved.get(&handle.variable).expect("the drag took it");
    assert_ne!(moved, as_f64(rest));
    panel.release(end);
    assert_eq!(panel.bytes(), before, "a drag writes nothing");

    // It stands where the pointer let go, and the pose reached for it.
    let dragged = panel.view().pose.unwrap().handles[0].position;
    assert_eq!(dragged, moved.map(|axis| axis as f32));
    let reached = panel.window_point(dragged);
    assert!(near(reached, end), "{reached:?}, {end:?}");

    // A press away from every target orbits, and leaves the targets where they are.
    let away = [end[0] + 80.0, end[1] + 80.0];
    panel.drag(away, [away[0] + 30.0, away[1]]);
    panel.release([away[0] + 30.0, away[1]]);
    assert_eq!(panel.view().moved.get(&handle.variable), Some(&moved));
    let turned = panel.window_point(dragged);
    assert!(!near(turned, end), "the camera turned around the pose");

    // Escape puts a drag back where it took the target from.
    let start = panel.window_point(dragged);
    panel.drag(start, [start[0] - 30.0, start[1] + 30.0]);
    assert_ne!(panel.view().moved.get(&handle.variable), Some(&moved));
    viewport::keys(&mut panel.app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut panel.app);
    assert_eq!(panel.view().moved.get(&handle.variable), Some(&moved));
    panel.release(start);

    // Keeping writes the default as one step, which undo takes back.
    panel.press("ik-keep");
    assert!(panel.view().moved.is_empty());
    let saved = panel.saved();
    let variable = saved
        .variables
        .iter()
        .find(|found| found.id == handle.variable);
    assert_eq!(
        variable.unwrap().default_value,
        Some(GraphValue::Vec3(moved))
    );
    assert_eq!(panel.view().pose.unwrap().handles[0].position, dragged);
    panel.undo();
    assert_eq!(panel.bytes(), before);

    // Reset drops a move without a word to the document.
    let start = panel.window_point(rest);
    let end = [start[0] + 15.0, start[1]];
    panel.drag(start, end);
    panel.release(end);
    assert_eq!(panel.view().moved.len(), 1);
    panel.press("ik-reset");
    assert!(panel.view().moved.is_empty());
    assert_eq!(panel.bytes(), before);
    panel.finish();
}
