use std::sync::Arc;

use acacia_animation2d::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, MeshAttachment2D, SKELETON2D_FORMAT_VERSION, SlotBlendMode,
    SlotData2D, StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, VertexVertices2D,
};
use acacia_animation2d::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, Curve2D, CurveSegment2D, DeformKey2D, DeformTimeline2D, Keyframe2D,
    StoredAnimationClip2D, Timeline2D,
};
use acacia_core::{AssetId, Color, NodePose2D, Vector2};
use acacia_editor::project::create_unimported_project_asset;
use acacia_editor::session::EditorSession;
use glam::Vec2;

use super::*;

fn open_test_session(root: &std::path::Path) -> EditorSession {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(
        root.join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-animation2d\"]\n",
    )
    .unwrap();
    EditorSession::open_project(root, None).unwrap().0
}

#[cfg(feature = "shell")]
#[test]
fn bezier_2d_curve_domain_matches_runtime_sampling_and_clamps_handles() {
    use crate::curve_domain::{Bezier2DCurveDomain, Bezier2DSpanMode};
    use acacia_animation2d::tracks::evaluate_bezier_2d;
    use acacia_editor_rs::{CurveDomain, CurvePoint};

    let domain = Bezier2DCurveDomain::new(2.0, [-10.0, 10.0], "deg");
    let handles = [0.4_f32, 8.0, 1.2, -4.0];
    let points = [
        CurvePoint::new(0.0, 0.0, Bezier2DSpanMode::Bezier(handles)),
        CurvePoint::new(1.5, 6.0, Bezier2DSpanMode::Linear),
        CurvePoint::new(2.0, 2.0, Bezier2DSpanMode::Stepped),
    ];

    for sample_t in [0.0_f32, 0.25, 0.75, 1.25, 1.5] {
        let editor_y = domain.sample(&points, f64::from(sample_t)) as f32;
        let runtime_y = evaluate_bezier_2d(0.0, 0.0, handles, 1.5, 6.0, sample_t);
        assert!(
            (editor_y - runtime_y).abs() < 1e-5,
            "CurveDomain sample {editor_y} must match runtime evaluate_bezier_2d {runtime_y} at t={sample_t}"
        );
    }

    // Out-of-range X handles clamp monotonically into [t0, t1].
    let clamped = domain.clamp_bezier_handles(0.5, 1.5, [-2.0, 3.0, 9.0, 4.0]).unwrap();
    assert_eq!(clamped[0], 0.5);
    assert_eq!(clamped[2], 1.5);
}

#[test]
fn set_clip_2d_key_curve_rejects_non_monotonic_bezier_and_rolls_back_valid_edits() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let mut session = open_test_session(&root);

    let clip_toml = "\
# Preserved clip comment
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"wave\"
duration = 1.0

[[timelines]]
kind = \"bone_rotate\"
bone = 0

[[timelines.keys]]
time = 0.0
values = [0.0]

[[timelines.keys]]
time = 1.0
values = [1.5]
";
    session
        .edit_context()
        .project(|svc, state| {
            create_unimported_project_asset(svc, state, "assets/clips/wave.acaciadata", clip_toml.as_bytes())
        })
        .unwrap();
    let clip_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/clips/wave.acaciadata")
        .unwrap()
        .id
        .clone();

    // Non-monotonic cx1 = 1.4 > t1 = 1.0 MUST be rejected before touching disk!
    let bad = set_clip_2d_key_curve(
        &mut session,
        &clip_id,
        0,
        0,
        &AuthoredKeyCurve2D::SingleBezier([1.4, 0.5, 0.8, 1.0]),
    );
    assert!(!bad.is_success(), "non-monotonic Bezier cx1 > t1 must fail validation");
    assert_eq!(
        std::fs::read_to_string(root.join("assets/clips/wave.acaciadata")).unwrap(),
        clip_toml
    );

    // Valid monotonic Bezier [0.25, 0.4, 0.75, 1.2] writes cleanly, keeps comments, and undoes in 1 step!
    let good = set_clip_2d_key_curve(
        &mut session,
        &clip_id,
        0,
        0,
        &AuthoredKeyCurve2D::SingleBezier([0.25, 0.4, 0.75, 1.2]),
    );
    assert!(good.is_success(), "valid Bezier edit must succeed: {good:?}");
    let disk = std::fs::read_to_string(root.join("assets/clips/wave.acaciadata")).unwrap();
    assert!(disk.contains("# Preserved clip comment"));
    assert!(disk.contains("curve = [0.25"));

    assert!(session.undo().is_success());
    assert_eq!(
        std::fs::read_to_string(root.join("assets/clips/wave.acaciadata")).unwrap(),
        clip_toml
    );
}

#[test]
fn isolated_skeletal_clip_preview_scrubs_bone_pose_and_ffd_without_world_side_effects() {
    let skel_id = AssetId::new();
    let skel = Arc::new(
        acacia_animation2d::engine::skeleton_from_stored(StoredSkeleton2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "preview_rig".into(),
            bones: vec![BoneData2D {
                name: "root".into(),
                parent: None,
                length: 10.0,
                setup: BonePose2D::new(NodePose2D::IDENTITY, Vector2::ZERO),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            }],
            slots: vec![SlotData2D {
                name: "banner".into(),
                bone: 0,
                attachment: Some("cloth".into()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            }],
            default_skin: StoredSkin2D {
                version: SKELETON2D_FORMAT_VERSION,
                name: "default".into(),
                skeleton: AssetId::NIL,
                bones: Vec::new(),
                ik_constraints: Vec::new(),
                transform_constraints: Vec::new(),
                path_constraints: Vec::new(),
                physics_constraints: Vec::new(),
                entries: vec![StoredSkinEntry2D {
                    slot: 0,
                    name: "cloth".into(),
                    attachment: Attachment2D::Mesh(MeshAttachment2D {
                        sprite: AssetId::new(),
                        uvs: vec![Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y],
                        vertices: VertexVertices2D::Local(vec![
                            Vector2::ZERO,
                            Vector2::new(8.0, 0.0),
                            Vector2::new(0.0, 8.0),
                        ]),
                        indices: vec![0, 1, 2],
                        hull_vertex_count: 3,
                        color: Color::WHITE,
                        parent_mesh: None,
                        deform_inherit: false,
                        sequence_frames: Vec::new(),
                    }),
                }],
            },
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            named_skins: Vec::new(),
            named_clips: Vec::new(),
        })
        .unwrap(),
    );

    let clip = Arc::new(
        acacia_animation2d::engine::clip_2d_from_stored(StoredAnimationClip2D {
            version: ANIMATION_CLIP_2D_FORMAT_VERSION,
            name: "scrub_test".into(),
            skeleton: skel_id,
            duration: 1.0,
            timelines: vec![
                Timeline2D::BoneTranslate {
                    bone: 0,
                    curve: Curve2D::new(vec![
                        Keyframe2D::linear(0.0, [0.0, 0.0]),
                        Keyframe2D::linear(1.0, [10.0, 4.0]),
                    ])
                    .unwrap(),
                },
                Timeline2D::Deform(DeformTimeline2D {
                    slot: 0,
                    skin: None,
                    attachment: "cloth".into(),
                    vertex_count: 3,
                    keys: vec![
                        DeformKey2D {
                            time: 0.0,
                            offset: 0,
                            deltas: vec![Vec2::ZERO],
                            curve: CurveSegment2D::Linear,
                        },
                        DeformKey2D {
                            time: 1.0,
                            offset: 0,
                            deltas: vec![Vec2::new(2.0, -4.0)],
                            curve: CurveSegment2D::Linear,
                        },
                    ],
                }),
            ],
            tags: Vec::new(),
            sync_markers: Vec::new(),
        })
        .unwrap(),
    );

    let mut preview = SkeletalClipPreview2D::new(skel, None, clip);
    preview.scrub_to(0.5);
    let root_world = preview.pose().bone_world_affine(0).unwrap();
    assert!((root_world.translation.x - 5.0).abs() < 1e-4);
    assert!((root_world.translation.y - 2.0).abs() < 1e-4);
    let ffd = preview.deform_offsets(0, "cloth").expect("active FFD offsets");
    assert!((ffd[0].x - 1.0).abs() < 1e-4);
    assert!((ffd[0].y + 2.0).abs() < 1e-4);
}
