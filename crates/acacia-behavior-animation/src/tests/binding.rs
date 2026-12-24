//! What `BehaviorAnimationPlugin` registers, and the configurations the
//! task types refuse when a graph binds.

use acacia_app::{App, MinimalPlugins};
use acacia_behavior::BehaviorPlugin;
use acacia_behavior::engine::NativeTaskSet;
use acacia_core::AssetId;

use super::fixture::{Node, Scene, Task, Value, bind, graph};
use crate::BehaviorAnimationPlugin;
#[cfg(feature = "animation3d")]
use crate::parameter::{FIRE_TRIGGER, SET_BOOL, SET_FLOAT, SET_INT, SET_VECTOR3};
use crate::playback::{STOP_PLAYBACK, WAIT_FOR_PLAYBACK};
#[cfg(feature = "animation3d")]
use crate::pose::{OBSERVE_MONTAGE_SLOT, OBSERVE_TAG, PLAY_MONTAGE, PLAY_STATE, QUEUE_STATE};
#[cfg(feature = "animation2d")]
use crate::sprite::{OBSERVE_FINISHED, OBSERVE_FRAME, PLAY_SPRITE_CLIP};

const SHARED: [&str; 2] = [STOP_PLAYBACK, WAIT_FOR_PLAYBACK];
#[cfg(feature = "animation2d")]
const SPRITE: [&str; 3] = [OBSERVE_FINISHED, OBSERVE_FRAME, PLAY_SPRITE_CLIP];
#[cfg(feature = "animation3d")]
const POSE: [&str; 10] = [
    OBSERVE_MONTAGE_SLOT,
    OBSERVE_TAG,
    PLAY_MONTAGE,
    PLAY_STATE,
    QUEUE_STATE,
    SET_BOOL,
    SET_INT,
    SET_FLOAT,
    SET_VECTOR3,
    FIRE_TRIGGER,
];

/// The ids of every task type this build has, in the order `task_types`
/// lists them.
fn ids() -> Vec<&'static str> {
    let ids = SHARED.to_vec();
    #[cfg(feature = "animation2d")]
    let ids = [ids, SPRITE.to_vec()].concat();
    #[cfg(feature = "animation3d")]
    let ids = [ids, POSE.to_vec()].concat();
    ids
}

/// The ids of the task types of a project that enables `packages`.
fn ids_with(packages: &[&str]) -> Vec<String> {
    crate::task_types(|package| packages.contains(&package))
        .iter()
        .map(|task_type| task_type.id().to_string())
        .collect()
}

/// The binding error of a graph that is the one task `task`.
fn refusal(scene: &Scene, task: Task) -> String {
    let root: Node = task.into();
    bind(scene, &graph(&root)).expect_err("the graph does not bind")
}

fn refused(detail: &str) -> String {
    format!("Behavior graph cannot bind its engine tasks. {detail}")
}

#[test]
fn the_shared_task_ids_are_stable() {
    assert_eq!(
        SHARED,
        ["acacia.animation.stop-playback", "acacia.animation.wait-for-playback"]
    );
}

#[cfg(feature = "animation2d")]
#[test]
fn the_sprite_task_ids_are_stable() {
    assert_eq!(
        SPRITE,
        [
            "acacia.animation2d.observe-finished",
            "acacia.animation2d.observe-frame",
            "acacia.animation2d.play-sprite-clip",
        ]
    );
}

#[cfg(feature = "animation3d")]
#[test]
fn the_pose_task_ids_are_stable() {
    assert_eq!(
        POSE,
        [
            "acacia.animation3d.observe-montage-slot",
            "acacia.animation3d.observe-tag",
            "acacia.animation3d.play-montage",
            "acacia.animation3d.play-state",
            "acacia.animation3d.queue-state",
            "acacia.animation3d.set-bool",
            "acacia.animation3d.set-int",
            "acacia.animation3d.set-float",
            "acacia.animation3d.set-vector3",
            "acacia.animation3d.fire-trigger",
        ]
    );
}

#[test]
fn a_project_without_an_animation_package_has_no_task_type() {
    assert_eq!(ids_with(&["acacia-behavior"]), Vec::<String>::new());
}

#[cfg(feature = "animation2d")]
#[test]
fn the_2d_animation_package_owns_the_shared_and_the_sprite_tasks() {
    assert_eq!(ids_with(&["acacia-animation2d"]), [&SHARED[..], &SPRITE].concat());
}

#[cfg(feature = "animation3d")]
#[test]
fn the_3d_animation_package_owns_the_shared_and_the_pose_tasks() {
    assert_eq!(ids_with(&["acacia-animation3d"]), [&SHARED[..], &POSE].concat());
}

#[test]
fn the_plugin_registers_every_task_type_of_the_enabled_packages() {
    assert_eq!(ids_with(&["acacia-animation2d", "acacia-animation3d"]), ids());

    let scene = Scene::new();
    for id in ids() {
        let message = refusal(&scene, Task::new(id).with("Unlisted", Value::Bool(true)));
        let unlisted = refused(&format!("Task type '{id}' has no field 'Unlisted'."));
        assert!(message.starts_with(&unlisted), "{message}");
    }
}

#[test]
fn the_plugin_added_before_the_behavior_plugin_registers_nothing() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(BehaviorAnimationPlugin::new(|_| true));
    app.add_plugin(BehaviorPlugin);

    let root: Node = Task::new(STOP_PLAYBACK).with("Playback", Value::Id(1)).into();
    let set = app.world.resource::<NativeTaskSet>();
    let message = set
        .bind(&graph(&root), &|_| Err(String::new()))
        .expect_err("nothing is registered")
        .to_string();
    assert_eq!(
        message,
        refused(&format!(
            "Task type '{STOP_PLAYBACK}' is not registered; no engine package of this game has it."
        ))
    );
}

#[cfg(feature = "animation2d")]
#[test]
fn an_empty_clip_is_refused_at_binding() {
    let scene = Scene::new();

    let message = refusal(
        &scene,
        Task::new(PLAY_SPRITE_CLIP).with("Clip", Value::Asset(AssetId::NIL)),
    );

    assert_eq!(
        message,
        refused(&format!(
            "Task type '{PLAY_SPRITE_CLIP}' field 'Clip' has an empty asset reference."
        ))
    );
}

#[test]
fn an_asset_nothing_knows_is_refused_at_binding() {
    let scene = Scene::new();
    let mut fields = Vec::new();
    #[cfg(feature = "animation2d")]
    fields.push((PLAY_SPRITE_CLIP, "Clip"));
    #[cfg(feature = "animation3d")]
    fields.push((PLAY_MONTAGE, "Montage"));

    for (id, field) in fields {
        let asset = AssetId::new();
        let message = refusal(&scene, Task::new(id).with(field, Value::Asset(asset)));
        assert_eq!(
            message,
            refused(&format!(
                "Task type '{id}' field '{field}' references asset '{asset}', which does not resolve to the \
                 field's type: asset {asset} is not cataloged"
            ))
        );
    }
}

#[cfg(feature = "animation2d")]
#[test]
fn an_asset_of_another_kind_is_refused_at_binding() {
    let mut scene = Scene::new();
    let graph_asset = scene.unloadable::<acacia_behavior::BehaviorGraph>();

    let message = refusal(
        &scene,
        Task::new(PLAY_SPRITE_CLIP).with("Clip", Value::Asset(graph_asset)),
    );

    assert_eq!(
        message,
        refused(&format!(
            "Task type '{PLAY_SPRITE_CLIP}' field 'Clip' references asset '{graph_asset}', which does not resolve to \
             the field's type."
        ))
    );
}

#[test]
fn a_value_of_the_wrong_kind_is_refused_at_binding() {
    let scene = Scene::new();
    let cases = [
        (
            Task::new(WAIT_FOR_PLAYBACK).with("Playback", Value::Int(1)),
            "field 'Playback' expects Identifier but the graph carries Int.",
        ),
        (
            Task::new(WAIT_FOR_PLAYBACK)
                .with("Playback", Value::Id(1))
                .with("Until", Value::Choice("Eventually")),
            "field 'Until' has no member 'Eventually'.",
        ),
        (
            Task::new(STOP_PLAYBACK)
                .with("Playback", Value::Id(1))
                .with("Stop", Value::Text("BlendOut".to_string())),
            "field 'Stop' expects Choice but the graph carries String.",
        ),
    ];
    for (task, detail) in cases {
        let id = task.id();
        assert_eq!(refusal(&scene, task), refused(&format!("Task type '{id}' {detail}")));
    }
}

#[cfg(feature = "animation3d")]
#[test]
fn a_parameter_of_the_wrong_kind_is_refused_at_binding() {
    let scene = Scene::new();
    let cases = [
        (
            Task::new(SET_FLOAT)
                .with("Parameter", Value::Text("speed".to_string()))
                .with("Value", Value::Bool(true)),
            "field 'Value' expects Float but the graph carries Bool.",
        ),
        (
            Task::new(SET_INT)
                .with("Parameter", Value::Int(1))
                .with("Value", Value::Int(1)),
            "field 'Parameter' expects String but the graph carries Int.",
        ),
    ];
    for (task, detail) in cases {
        let id = task.id();
        assert_eq!(refusal(&scene, task), refused(&format!("Task type '{id}' {detail}")));
    }
}

#[test]
fn a_required_field_left_out_is_refused_at_binding() {
    let scene = Scene::new();
    let mut cases = vec![
        (Task::new(WAIT_FOR_PLAYBACK), "Playback"),
        (Task::new(STOP_PLAYBACK), "Playback"),
    ];
    #[cfg(feature = "animation2d")]
    cases.extend([
        (Task::new(PLAY_SPRITE_CLIP), "Clip"),
        (Task::new(OBSERVE_FRAME), "Frame"),
    ]);
    #[cfg(feature = "animation3d")]
    cases.extend([
        (Task::new(PLAY_MONTAGE), "Montage"),
        (Task::new(OBSERVE_TAG), "Tag"),
        (Task::new(OBSERVE_MONTAGE_SLOT), "Slot"),
        (
            Task::new(SET_BOOL).with("Parameter", Value::Text("armed".to_string())),
            "Value",
        ),
        (Task::new(FIRE_TRIGGER), "Parameter"),
        (
            Task::new(SET_VECTOR3)
                .with("Parameter", Value::Text("aim".to_string()))
                .with("X", Value::Float(0.0))
                .with("Y", Value::Float(0.0)),
            "Z",
        ),
        (Task::new(PLAY_STATE).with("Channel", Value::Id(1)), "State"),
        (
            Task::new(QUEUE_STATE)
                .with("Channel", Value::Id(1))
                .with("State", Value::Id(1)),
            "Playback",
        ),
    ]);
    for (task, field) in cases {
        let id = task.id();
        assert_eq!(
            refusal(&scene, task),
            refused(&format!("Task type '{id}' field '{field}' has no value."))
        );
    }
}

#[cfg(feature = "animation2d")]
#[test]
fn a_configured_task_binds() {
    let mut scene = Scene::new();
    let clip = scene.sprite_clip(2, 0.25);

    let root = Node::Task(super::play_sprite(clip, 1).with("Speed", Value::Float(2.0)));

    assert!(bind(&scene, &graph(&root)).is_ok());
}
