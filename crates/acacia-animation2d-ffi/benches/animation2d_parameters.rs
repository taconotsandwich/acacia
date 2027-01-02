//! Scripts that set and read one float parameter of each `Animator2D` of a crowd,
//! through the exports C# calls.

use std::hint::black_box;
use std::sync::Arc;

use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind, AnimationParameterName,
};
use acacia_animation2d::AnimationPlugin2D;
use acacia_animation2d::engine::{animator_2d_new, animator_2d_set_graph_handle, skeleton_from_stored};
use acacia_animation2d::graph::{AnimationGraph2DDescriptor, AnimationNode2DDescriptor, compile_descriptor_2d};
use acacia_animation2d::skeleton::{
    BoneData2D, BoneInheritMode, BonePose2D, SKELETON2D_FORMAT_VERSION, StoredSkeleton2D, StoredSkin2D,
};
use acacia_animation2d_ffi::{acacia_animator2d_get_float, acacia_animator2d_set_float};
use acacia_app::App;
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use acacia_core::AssetId;
use acacia_ecs::{FrameExecution, World};
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred, take_commands_for};
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_value::Value;
use criterion::{BatchSize, Criterion, criterion_main};

const CHARACTERS: usize = 1024;
const PARAMETER: &str = "speed";

/// The parameters of a character's graph: eight floats, four bools, two ints and
/// two triggers.
fn character_parameters() -> Vec<AnimationParameterDescriptor> {
    let floats = [
        PARAMETER,
        "turn",
        "lean",
        "strafe",
        "aim_pitch",
        "aim_yaw",
        "fatigue",
        "slope",
    ]
    .map(|name| (name, AnimationParameterKind::Float, Value::Float(0.0)));
    let bools = ["grounded", "armed", "crouched", "sprinting"]
        .map(|name| (name, AnimationParameterKind::Bool, Value::Bool(false)));
    let ints = ["combo", "weapon"].map(|name| (name, AnimationParameterKind::Int, Value::Int(0)));
    let triggers = ["jump", "attack"].map(|name| (name, AnimationParameterKind::Trigger, Value::Bool(false)));
    floats
        .into_iter()
        .chain(bools)
        .chain(ints)
        .chain(triggers)
        .zip(1..)
        .map(|((name, kind, default_value), id)| AnimationParameterDescriptor {
            id: AnimationParameterId(id),
            name: name.into(),
            kind,
            default_value,
        })
        .collect()
}

fn one_bone_skeleton() -> StoredSkeleton2D {
    StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "rig".into(),
        bones: vec![BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        }],
        slots: Vec::new(),
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries: Vec::new(),
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    }
}

fn app_world(app: &mut App) -> &mut World {
    &mut app.world
}

/// A crowd of animators that share one graph, whose scripts run inside deferred
/// dispatch when `deferred`.
struct Crowd {
    app: InstalledWorld<App>,
    characters: Vec<FfiEntity>,
    parameter: AnimationParameterName,
}

impl Crowd {
    fn new(deferred: bool) -> Self {
        acacia_animation2d_ffi::register();
        let mut app = Box::new(App::new());
        app.add_plugin(AnimationPlugin2D);
        app.add_resource(acacia_app::engine::TimeState::new().into_time());
        let skeleton = Arc::new(skeleton_from_stored(one_bone_skeleton()).expect("the skeleton is valid"));
        let graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
            skeleton_id: AssetId::NIL,
            parameters: character_parameters(),
            slots: Vec::new(),
            nodes: vec![AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) }],
            output: AnimationNodeId(1),
            source_nodes: Vec::new(),
        });
        let graph = Arc::new(graph.expect("the graph compiles"));
        let (skeleton_id, graph_id) = (AssetId::new(), AssetId::new());
        let characters = (0..CHARACTERS)
            .map(|_| {
                let mut animator = animator_2d_new(Handle::from_loaded(skeleton_id, Arc::clone(&skeleton)));
                animator_2d_set_graph_handle(&mut animator, Handle::from_loaded(graph_id, Arc::clone(&graph)));
                let entity = app.world.spawn();
                app.world.add_component(entity, animator);
                entity.into()
            })
            .collect();
        let App { world, schedule, .. } = &mut *app;
        schedule.run_frame(world, FrameExecution::UpdateOnly);
        let Ok(app) = InstalledWorld::install(app, app_world) else {
            panic!("a world is already bound on this thread");
        };
        if deferred {
            enter_deferred();
        }
        Self {
            app,
            characters,
            parameter: AnimationParameterName::new(PARAMETER),
        }
    }

    fn set(&mut self) {
        for (index, &entity) in self.characters.iter().enumerate() {
            let status = acacia_animator2d_set_float(entity, self.parameter.raw(), index as f32);
            assert_eq!(status, StatusCode::Ok);
        }
    }

    fn get(&mut self) {
        for &entity in &self.characters {
            let mut value = f32::NAN;
            let status = acacia_animator2d_get_float(entity, self.parameter.raw(), Out::from(&mut value));
            assert_eq!(status, StatusCode::Ok);
            black_box(value);
        }
    }
}

impl Drop for Crowd {
    /// Discards the sets nothing applied, so the next crowd starts without them.
    fn drop(&mut self) {
        exit_deferred();
        self.app.with_owner(|app| drop(take_commands_for(&app.world)));
    }
}

fn animation2d_parameters(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("scripting-rs.animation2d-parameters");
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.animation2d-parameters.set-float.immediate.1024", false),
            ("scripting-rs.animation2d-parameters.set-float.deferred.1024", true),
        ],
        |b, &deferred| {
            b.iter_batched_ref(|| Crowd::new(deferred), Crowd::set, BatchSize::PerIteration);
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.animation2d-parameters.get-float.immediate.1024", false),
            ("scripting-rs.animation2d-parameters.get-float.deferred.1024", true),
        ],
        |b, &deferred| {
            b.iter_batched_ref(|| Crowd::new(deferred), Crowd::get, BatchSize::PerIteration);
        }
    );
    group.finish();
}

instruction_group!(benches, animation2d_parameters);
criterion_main!(benches);
