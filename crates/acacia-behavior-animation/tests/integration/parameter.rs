//! The pose parameter tasks on an `Animator3D`.

use acacia_animation_core::AnimationParameterName;
use acacia_animation3d::Animator3D;
use acacia_animation3d::engine;
use acacia_animation3d::graph::node::AnimationGraph3D;
use acacia_behavior::LayerStatus;
use acacia_core::AssetId;
use glam::Vec3;

use super::fixture::{Brain, FRAME, Scene, Value};
use super::pose_scene::{PoseRig, rigged};
use super::tasks::{fire_trigger, set_bool, set_float, set_int, set_vector3};

const WHILE_RUNNING: Value = Value::Choice("WhileRunning");

fn get<R>(scene: &Scene, rig: &PoseRig, read: impl FnOnce(&Animator3D) -> Option<R>) -> R {
    scene.read(rig.entity, read).expect("the graph declares the parameter")
}

fn set_speed(scene: &mut Scene, rig: &PoseRig, value: f32) {
    scene.write(rig.entity, |animator: &mut Animator3D| {
        let write =
            engine::check_set_float(animator, AnimationParameterName::new("speed"), value).expect("speed is a float");
        engine::apply_set_float(animator, write);
    });
}

fn trigger_set(scene: &Scene, rig: &PoseRig) -> bool {
    scene.read(rig.entity, |animator: &Animator3D| {
        let index = acacia_animation_core::engine::parameter_layout_trigger_index(
            engine::animator_parameter_layout(animator),
            "go",
        )
        .expect("the graph declares the trigger");
        engine::animator_parameters(animator).trigger(index)
    })
}

#[test]
fn a_set_writes_its_value_and_succeeds() {
    let (mut scene, rig) = rigged();

    for node in [
        set_float("speed", 2.5),
        set_bool("armed", true),
        set_int("combo", 3),
        set_vector3("aim", 1.0, 2.0, 3.0),
    ] {
        assert_eq!(
            Brain::new(&mut scene, rig.entity, node).frame(&mut scene),
            LayerStatus::Success
        );
    }

    assert_eq!(
        get(&scene, &rig, |animator| engine::animator_get_float(
            animator,
            AnimationParameterName::new("speed")
        )),
        2.5
    );
    assert!(get(&scene, &rig, |animator| engine::animator_get_bool(
        animator,
        AnimationParameterName::new("armed")
    )));
    assert_eq!(
        get(&scene, &rig, |animator| engine::animator_get_int(
            animator,
            AnimationParameterName::new("combo")
        )),
        3
    );
    assert_eq!(
        get(&scene, &rig, |animator| engine::animator_get_vec3(
            animator,
            AnimationParameterName::new("aim")
        )),
        Vec3::new(1.0, 2.0, 3.0)
    );
    assert!(scene.failures().is_empty());
}

#[test]
fn a_task_arriving_before_the_graph_waits_for_it() {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    let rig = PoseRig::unstepped(&mut scene, entity);
    let mut brain = Brain::new(&mut scene, entity, set_float("speed", 4.0));

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    assert_eq!(
        get(&scene, &rig, |animator| engine::animator_get_float(
            animator,
            AnimationParameterName::new("speed")
        )),
        4.0
    );
}

#[test]
fn a_graph_that_cannot_arrive_makes_every_parameter_unknown() {
    let mut scene = Scene::new();
    let nothing = scene.spawn();
    scene.pose_animator(nothing, AssetId::new());
    let broken = scene.spawn();
    let unloadable = scene.unloadable::<AnimationGraph3D>();
    scene.pose_animator(broken, unloadable);

    for entity in [nothing, broken] {
        let mut brain = Brain::new(&mut scene, entity, set_float("speed", 4.0));
        assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Failure);
        let failures = scene.failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, "UnknownParameter");
        assert_eq!(failures[0].message, "The graph declares no parameter 'speed'.");
    }
}

#[test]
fn an_override_lasts_as_long_as_its_task() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        set_float("speed", 5.0).with("Scope", WHILE_RUNNING),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(scene.float(rig.entity, "speed"), Some(5.0));
    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(scene.float(rig.entity, "speed"), Some(5.0));

    brain.stop(&mut scene);

    assert_eq!(scene.float(rig.entity, "speed"), Some(1.0));
}

#[test]
fn an_ending_override_leaves_a_newer_value_alone() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        set_float("speed", 5.0).with("Scope", WHILE_RUNNING),
    );
    brain.frame(&mut scene);

    set_speed(&mut scene, &rig, 9.0);
    brain.stop(&mut scene);

    assert_eq!(scene.float(rig.entity, "speed"), Some(9.0));
}

#[test]
fn a_fired_trigger_is_set_for_the_next_evaluation_only() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(&mut scene, rig.entity, fire_trigger("go"));

    assert_eq!(brain.tick(&mut scene), LayerStatus::Success);
    assert!(trigger_set(&scene, &rig));

    scene.step(FRAME);
    assert!(!trigger_set(&scene, &rig));
}

#[test]
fn a_parameter_of_another_kind_is_an_explicit_failure() {
    let cases = [
        (set_float("armed", 1.0), "Parameter 'armed' is Bool, not Float."),
        (set_bool("speed", true), "Parameter 'speed' is Float, not Bool."),
        (set_int("speed", 1), "Parameter 'speed' is Float, not Int."),
        (
            set_vector3("speed", 1.0, 2.0, 3.0),
            "Parameter 'speed' is Float, not Vector3.",
        ),
        (fire_trigger("speed"), "Parameter 'speed' is Float, not Trigger."),
        (set_float("go", 1.0), "Parameter 'go' is Trigger, not Float."),
    ];
    for (node, message) in cases {
        let (mut scene, rig) = rigged();
        let mut brain = Brain::new(&mut scene, rig.entity, node);

        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

        let failures = scene.failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, "IncompatibleParameter");
        assert_eq!(failures[0].message, message);
        assert_eq!(scene.float(rig.entity, "speed"), Some(1.0));
    }
}

#[test]
fn a_parameter_the_graph_lacks_is_an_explicit_failure() {
    for node in [
        set_float("nope", 1.0),
        set_bool("nope", true),
        set_int("nope", 1),
        set_vector3("nope", 1.0, 2.0, 3.0),
        fire_trigger("nope"),
    ] {
        let (mut scene, rig) = rigged();
        let mut brain = Brain::new(&mut scene, rig.entity, node);

        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

        let failures = scene.failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, "UnknownParameter");
        assert_eq!(failures[0].message, "The graph declares no parameter 'nope'.");
    }
}

#[test]
fn a_non_finite_value_is_an_explicit_failure_and_writes_nothing() {
    let (mut scene, rig) = rigged();

    for node in [
        set_float("speed", f32::NAN),
        set_float("speed", f32::INFINITY).with("Scope", WHILE_RUNNING),
        set_vector3("aim", 1.0, f32::INFINITY, 3.0),
        set_vector3("aim", f32::NAN, 2.0, 3.0).with("Scope", WHILE_RUNNING),
    ] {
        let mut brain = Brain::new(&mut scene, rig.entity, node);
        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);
        assert_eq!(scene.failure_kinds(), ["InvalidConfiguration"]);
    }

    assert_eq!(scene.float(rig.entity, "speed"), Some(1.0));
    assert_eq!(
        get(&scene, &rig, |animator| engine::animator_get_vec3(
            animator,
            AnimationParameterName::new("aim")
        )),
        Vec3::ZERO
    );
}

#[test]
fn a_missing_animator_or_unbound_target_is_an_explicit_failure() {
    let mut scene = Scene::new();
    let plain = scene.spawn();

    let mut missing = Brain::new(&mut scene, plain, set_float("speed", 1.0));
    assert_eq!(missing.frame(&mut scene), LayerStatus::Failure);
    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "MissingAnimator");
    assert_eq!(failures[0].message, "The target has no Animator3D.");

    let mut unbound = Brain::new(&mut scene, plain, set_float("speed", 1.0).with("Target", Value::Id(5)));
    assert_eq!(unbound.frame(&mut scene), LayerStatus::Failure);
    assert_eq!(scene.failure_kinds(), ["InvalidTarget"]);
}

#[test]
fn a_set_on_a_bound_target_writes_that_animator() {
    let mut scene = Scene::new();
    let owner = scene.spawn();
    let other = scene.spawn();
    let rig = PoseRig::new(&mut scene, other);
    let mut brain = Brain::new(&mut scene, owner, set_int("combo", 7).with("Target", Value::Id(2)));
    brain.bind_target(2, rig.entity);

    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    assert_eq!(
        get(&scene, &rig, |animator| engine::animator_get_int(
            animator,
            AnimationParameterName::new("combo")
        )),
        7
    );
}
