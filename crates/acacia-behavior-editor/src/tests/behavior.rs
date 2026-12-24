use super::*;
use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_graph::descriptor;

#[test]
fn the_engine_tasks_are_offered_with_no_project_open() {
    let schema = BehaviorGraph.schema();
    let task_types = acacia_behavior_animation::task_types();

    for id in ["acacia.animation2d.play-sprite-clip", "acacia.animation3d.play-montage"] {
        assert!(task_types.iter().any(|task_type| task_type.id() == id), "{id}");
    }
    for task_type in &task_types {
        let kind = descriptor(&format!("{}{}", Keys::TASK_KIND_PREFIX, task_type.id())).expect("a node kind key");
        assert!(schema.node_kind(&kind.key).is_some(), "{}", task_type.id());
    }
}
