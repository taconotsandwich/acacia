//! What a frame of the whole plugin marks changed while nothing moves.

use std::collections::BTreeMap;

use acacia_core::{SkinInfluence, SkinInfluences};
use acacia_ecs::{ChangeReader, Entity, Parent, Transform3D};
use acacia_loader::Handle;
use acacia_render3d::{LodIndex, MeshFilter, SkinnedMeshRenderer};
use glam::Mat4;

use super::deformation_bounds::loaded;
use super::*;
use crate::components::{PoseOutput, SkeletonRef, SkinRef, TransformAnimationTarget3D};
use crate::graph::node::{AnimationGraph, GraphNode};
use crate::morph::{MorphTarget, MorphTargetData, MorphTargetRef, MorphWeights};
use crate::skeleton::Skeleton;
use crate::skinning::{Skin, SkinningData};

const BONES: u16 = 2;

/// Frames in which every asset, pose and world transform of the scene settles.
const SETTLING_FRAMES: usize = 4;

fn spawn_placed(app: &mut App, local: Transform3D, parent: Option<Entity>) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(entity, local);
    app.world.insert(entity, WorldTransform3D::identity());
    if let Some(parent) = parent {
        app.world.insert(entity, Parent(parent));
    }
    entity
}

/// A turned and unevenly scaled placement, whose world matrix does not come
/// apart into the numbers it was made of.
fn turned() -> Transform3D {
    Transform3D::identity()
        .with_local_position(Vec3::new(3.1, -0.7, 2.3))
        .with_local_rotation(Quat::from_euler(glam::EulerRot::XYZ, 0.3, 1.1, -0.4))
        .with_local_scale(Vec3::new(1.3, 0.7, 2.1))
}

fn spawn_animator(app: &mut App, animator: Animator3D) -> Entity {
    let bone = |y| BoneTransform {
        translation: Vec3::new(0.0, y, 0.0),
        rotation: Quat::from_rotation_z(0.2),
        scale: Vec3::ONE,
    };
    let skeleton = Skeleton::new(
        vec!["root".into(), "tip".into()],
        vec![-1, 0],
        vec![bone(0.0), bone(1.0)],
        vec![Mat4::IDENTITY; BONES as usize],
    );
    let entity = spawn_placed(app, turned(), None);
    app.world.insert(entity, animator);
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: loaded(skeleton),
        },
    );
    app.world.insert(entity, PoseOutput::new(BONES));
    app.world.insert(entity, SkinningData { matrices: Vec::new() });
    app.world.insert(entity, MorphWeights { weights: Vec::new() });
    entity
}

/// A skinned mesh that can morph, moved by a bone of the animator `parent`
/// and voting for the animator's bone detail.
fn spawn_mesh(app: &mut App, parent: Entity) {
    let mesh = spawn_placed(app, Transform3D::identity(), Some(parent));
    app.world.insert(
        mesh,
        TransformAnimationTarget3D {
            bone_index: 1,
            import_scale: 1.0,
        },
    );
    app.world.insert(mesh, MeshFilter::new(Handle::new(AssetId::NIL)));
    app.world.insert(mesh, SkinnedMeshRenderer::default());
    app.world.insert(mesh, SkinningData { matrices: Vec::new() });
    app.world.insert(
        mesh,
        SkinRef {
            skin: loaded(Skin {
                skeleton_id: AssetId::NIL,
                influences: SkinInfluences::new(vec![1], vec![SkinInfluence::default()]).unwrap(),
                bind_correction: Vec::new(),
            }),
        },
    );
    app.world.insert(
        mesh,
        MorphTargetRef {
            morphs: loaded(MorphTargetData {
                vertex_count: 1,
                targets: vec![MorphTarget {
                    name: "smile".into(),
                    default_weight: 0.0,
                    position_deltas: vec![[1.0, 0.0, 0.0]],
                    normal_deltas: Vec::new(),
                }],
            }),
        },
    );
    app.world.insert(mesh, MorphWeights { weights: Vec::new() });
    app.world.insert(mesh, LodIndex(1));
}

#[test]
fn an_idle_frame_marks_only_these_components_changed() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);

    let resting = loaded(AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: vec![GraphNode::RestPose { out: 0 }, GraphNode::Output { input: 0 }],
        parameter_layout: ParameterLayout::default(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 0,
        state_metadata: Vec::new(),
    });
    let settled = spawn_animator(&mut app, Animator3D::from_graph_handle(resting));
    spawn_mesh(&mut app, settled);
    let without_graph = spawn_animator(&mut app, Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()));
    spawn_mesh(&mut app, without_graph);

    let without_skeleton = spawn_animator(&mut app, Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()));
    app.world.insert(
        without_skeleton,
        SkeletonRef {
            skeleton: Handle::new(AssetId::NIL),
        },
    );
    spawn_mesh(&mut app, without_skeleton);

    let socket = spawn_placed(&mut app, Transform3D::identity(), None);
    app.world.insert(
        socket,
        SocketAttachment {
            skeleton_entity: settled,
            bone_index: 1,
            local_offset: BoneTransform {
                translation: Vec3::Z,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    spawn_placed(&mut app, turned(), Some(socket));
    let prop = spawn_placed(&mut app, turned(), None);
    spawn_placed(&mut app, turned(), Some(prop));

    for _ in 0..SETTLING_FRAMES {
        app.update();
    }
    assert_eq!(
        app.world.get::<Animator3D>(settled).unwrap().lod_level,
        1,
        "the mesh sets its animator's bone detail"
    );
    let reader = ChangeReader::from_cursor(app.world.change_cursor());
    app.update();
    let read = app.world.change_read(&reader);
    let changed: BTreeMap<_, _> = app
        .world
        .component_registry()
        .iter()
        .filter_map(|component| {
            let rows = app.world.iter_component_changes_by_id(component.type_id, read).count();
            (rows > 0).then_some((component.name, rows))
        })
        .collect();

    let expected = BTreeMap::from([
        ("Animator3D", 3),
        ("MorphWeights", 2),
        ("PoseOutput", 1),
        ("RootMotionDelta", 3),
        ("SkinnedMeshRenderer", 3),
        ("SkinningData", 3),
        ("Transform3D", 3),
        ("WorldTransform3D", 10),
    ]);
    assert_eq!(changed, expected);
}
