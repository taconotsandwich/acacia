use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};

use acacia_animation2d::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, ClippingAttachment2D, MeshAttachment2D,
    SKELETON2D_FORMAT_VERSION, Skeleton2D, SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D,
    StoredSkinEntry2D, VertexVertices2D,
};
use acacia_animation2d::{AnimationPlugin2D, SkeletonRenderer};
use acacia_animation2d_import::{BoneSegment2D, SpriteMeshBakeOptions};
use acacia_app::{App, SortOrder};
use acacia_core::{AssetId, Color, Entity, NodePose2D};
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_editor::project::{EditorProjectError, create_unimported_project_asset, import_project_asset};
use acacia_editor::session::EditorSession;
use acacia_loader::Handle;
use glam::{Affine2, Vec2, Vec3};

use super::*;
#[cfg(feature = "world-view")]
use crate::world_view::{SkeletonPicking2D, SkeletonStrokeMode2D, SkeletonViewportOverlayState2D};

fn build_test_skeleton_with_clipped_triangle() -> Skeleton2D {
    acacia_animation2d::engine::skeleton_from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "pick_rig".into(),
        bones: vec![BoneData2D {
            name: "root".into(),
            parent: None,
            length: 10.0,
            setup: BonePose2D::new(NodePose2D::IDENTITY, Vec2::ZERO),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        }],
        slots: vec![
            SlotData2D {
                name: "clip_slot".into(),
                bone: 0,
                attachment: Some("mask".into()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            },
            SlotData2D {
                name: "mesh_slot".into(),
                bone: 0,
                attachment: Some("tri".into()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            },
        ],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries: vec![
                // Clip mask restricts X to [0..10], Y to [0..20] (clips away the X > 10 half!).
                StoredSkinEntry2D {
                    slot: 0,
                    name: "mask".into(),
                    attachment: Attachment2D::Clipping(ClippingAttachment2D {
                        end_slot: None,
                        vertices: VertexVertices2D::Local(vec![
                            Vec2::new(0.0, 0.0),
                            Vec2::new(10.0, 0.0),
                            Vec2::new(10.0, 20.0),
                            Vec2::new(0.0, 20.0),
                        ]),
                    }),
                },
                // Triangle spans (0,0) -> (20,0) -> (0,20).
                StoredSkinEntry2D {
                    slot: 1,
                    name: "tri".into(),
                    attachment: Attachment2D::Mesh(MeshAttachment2D {
                        sprite: AssetId::new(),
                        uvs: vec![Vec2::ZERO, Vec2::X, Vec2::Y],
                        vertices: VertexVertices2D::Local(vec![
                            Vec2::new(0.0, 0.0),
                            Vec2::new(20.0, 0.0),
                            Vec2::new(0.0, 20.0),
                        ]),
                        indices: vec![0, 1, 2],
                        hull_vertex_count: 3,
                        color: Color::WHITE,
                        parent_mesh: None,
                        deform_inherit: false,
                        sequence_frames: Vec::new(),
                    }),
                },
            ],
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    })
    .expect("valid test skeleton")
}

#[test]
fn deformed_triangle_picking_respects_clipping_masks_triangle_gaps_and_sort_order() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.world.register_component::<Transform2D>("Transform2D");

    let skel = Arc::new(build_test_skeleton_with_clipped_triangle());
    let skel_handle = Handle::from_loaded(AssetId::new(), skel);

    let back_entity = app.world.spawn();
    app.world.add_component(
        back_entity,
        acacia_animation2d::engine::animator_2d_new(skel_handle.clone()),
    );
    let mut back_renderer = SkeletonRenderer::default();
    acacia_animation2d::engine::apply_skeleton_renderer_sort_order(&mut back_renderer, SortOrder::new(1));
    app.world.add_component(back_entity, back_renderer);
    app.world.add_component(back_entity, WorldTransform2D::identity());

    let front_entity = app.world.spawn();
    app.world
        .add_component(front_entity, acacia_animation2d::engine::animator_2d_new(skel_handle));
    let mut front_renderer = SkeletonRenderer::default();
    acacia_animation2d::engine::apply_skeleton_renderer_sort_order(&mut front_renderer, SortOrder::new(5));
    app.world.add_component(front_entity, front_renderer);
    app.world.add_component(front_entity, WorldTransform2D::identity());

    let accept_all = |_: Entity| true;

    // Inside unclipped triangle region (3, 3): front_entity (SortOrder 5) wins over back_entity (SortOrder 1).
    let (_, picked) =
        acacia_animation2d::engine::pick_skeleton_2d_at(&app.world, Vec2::new(3.0, 3.0), accept_all).expect("hit");
    assert_eq!(picked, front_entity);

    // Inside original triangle (14, 2), which is clipped away by `mask` (X in [0..10]): must NOT pick!
    assert!(
        acacia_animation2d::engine::pick_skeleton_2d_at(&app.world, Vec2::new(14.0, 2.0), accept_all).is_none(),
        "triangle portion outside ClippingAttachment2D must not pick"
    );

    // Inside AABB [0..10]x[0..20] but outside hypotenuse `x + y <= 20`, e.g. (9, 15): must NOT pick!
    assert!(
        acacia_animation2d::engine::pick_skeleton_2d_at(&app.world, Vec2::new(9.0, 15.0), accept_all).is_none(),
        "transparent gap outside triangle hypotenuse must not pick"
    );
}

fn tiny_test_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 255]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn open_test_animation2d_session(root: &std::path::Path) -> EditorSession {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-animation2d\"]\n",
    )
    .unwrap();
    EditorSession::open_project(root, None).unwrap().0
}

#[test]
fn rig_and_constraint_edits_preserve_comments_reject_cycles_and_undo_cleanly() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let mut session = open_test_animation2d_session(&root);

    let initial_skeleton = "\
# Preserved header comment on skeleton2d
type = \"acacia.animation2d.skeleton2d\"
schema = \"acacia.skeleton_2d\"
version = 0
name = \"hero\"

[[bones]]
name = \"root\"
length = 10.0

[[slots]]
name = \"body\"
bone = 0
";
    session
        .edit_context()
        .project(|svc, state| {
            create_unimported_project_asset(svc, state, "assets/rigs/hero.acaciadata", initial_skeleton.as_bytes())
        })
        .unwrap();
    let skel_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/rigs/hero.acaciadata")
        .unwrap()
        .id
        .clone();

    assert!(add_skeleton_2d_bone(&mut session, &skel_id, "arm", Some(0), 12.0, [10.0, 0.0], 0.0).is_success());
    assert!(add_skeleton_2d_bone(&mut session, &skel_id, "hand", Some(1), 6.0, [12.0, 0.0], 0.0).is_success());
    assert!(add_skeleton_2d_bone(&mut session, &skel_id, "ik_target", Some(0), 0.0, [20.0, 5.0], 0.0).is_success());

    // Self-parenting or reparenting `root` (0) under its descendant `hand` (2) must fail without touching disk!
    let cycle_attempt = reparent_skeleton_2d_bone(&mut session, &skel_id, 0, Some(2));
    assert!(!cycle_attempt.is_success(), "bone parent cycle must be rejected");

    // Configure a valid 2-bone IK constraint (`arm` -> `hand` targeting `ik_target`).
    let ik_spec = ConstraintAuthoringSpec2D::IK {
        name: "arm_ik".into(),
        order: 0,
        bones: vec![1, 2],
        target: 3,
        bend_direction: 1,
        compress: false,
        stretch: true,
        uniform: false,
        softness: 0.1,
        mix: 1.0,
    };
    assert!(upsert_skeleton_2d_constraint(&mut session, &skel_id, &ik_spec).is_success());

    let disk_after = std::fs::read_to_string(root.join("assets/rigs/hero.acaciadata")).unwrap();
    assert!(
        disk_after.contains("# Preserved header comment on skeleton2d"),
        "toml_edit must preserve untouched comments"
    );
    assert!(disk_after.contains("arm_ik"));

    // Undo removes the IK constraint in one step.
    assert!(session.undo().is_success());
    let disk_undone = std::fs::read_to_string(root.join("assets/rigs/hero.acaciadata")).unwrap();
    assert!(!disk_undone.contains("arm_ik"));
    assert!(session.redo().is_success());
    assert!(
        std::fs::read_to_string(root.join("assets/rigs/hero.acaciadata"))
            .unwrap()
            .contains("arm_ik")
    );
}

#[cfg(feature = "world-view")]
#[test]
fn weight_brush_and_ffd_strokes_record_one_undo_step_per_stroke_and_zero_on_cancel() {
    use acacia_editor_host::viewport_contract::ViewportViewMode;
    use acacia_editor_host::world_view::extensions::{
        WorldViewContext, WorldViewExtension, WorldViewInfo, WorldViewPointer, WorldViewPointerOutcome,
        WorldViewPointerPhase, WorldViewProjection, WorldViewSurface,
    };
    use acacia_editor_theme::viewport::ViewportPalette;

    struct Ortho2DProj;
    impl WorldViewProjection for Ortho2DProj {
        fn rect_2d(&self) -> Option<[f32; 4]> {
            Some([-50.0, -50.0, 50.0, 50.0])
        }
        fn screen_camera_preview_rect(&self) -> Option<(Entity, [u32; 4])> {
            None
        }
        fn screen_camera_rect(&self, _: Entity) -> Option<[u32; 4]> {
            None
        }
        fn viewport_frame_rect(&self) -> Option<[u32; 4]> {
            None
        }
        fn screen_point(&self, world: Vec3) -> Option<[f32; 2]> {
            Some([(world.x + 50.0) * 2.0, (50.0 - world.y) * 2.0])
        }
    }

    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let mut session = open_test_animation2d_session(&root);

    let skel_toml = "\
type = \"acacia.animation2d.skeleton2d\"
schema = \"acacia.skeleton_2d\"
version = 0
name = \"hero\"

[[bones]]
name = \"root\"
length = 10.0

[[bones]]
name = \"spine\"
parent = 0
length = 10.0

[[slots]]
name = \"torso_slot\"
bone = 0
";
    let skin_toml = "\
type = \"acacia.animation2d.skin2d\"
schema = \"acacia.skin_2d\"
version = 0
name = \"armor\"
skeleton = \"project://assets/rigs/hero.acaciadata\"

[[entries]]
slot = 0
name = \"chest\"
[entries.attachment]
kind = \"mesh\"
sprite = \"project://assets/chest.png\"
uvs = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
indices = [0, 1, 2]
hull_vertex_count = 3
[entries.attachment.vertices]
kind = \"local\"
points = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]]
";
    let clip_toml = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"bend\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 1.0
";
    let png = tiny_test_png();
    session
        .edit_context()
        .project::<(), EditorProjectError>(|svc, state| {
            create_unimported_project_asset(svc, state, "assets/chest.png", &png)?;
            create_unimported_project_asset(svc, state, "assets/rigs/hero.acaciadata", skel_toml.as_bytes())?;
            create_unimported_project_asset(svc, state, "assets/skins/armor.acaciadata", skin_toml.as_bytes())?;
            create_unimported_project_asset(svc, state, "assets/clips/bend.acaciadata", clip_toml.as_bytes())?;
            import_project_asset(svc, state, "assets/chest.png", true)?;
            import_project_asset(svc, state, "assets/rigs/hero.acaciadata", true)?;
            import_project_asset(svc, state, "assets/skins/armor.acaciadata", true)?;
            import_project_asset(svc, state, "assets/clips/bend.acaciadata", true)?;
            Ok(())
        })
        .unwrap();
    let snapshot = session.snapshot();
    let skin_id = snapshot
        .assets
        .iter()
        .find(|a| a.path == "assets/skins/armor.acaciadata")
        .unwrap()
        .id
        .clone();
    let clip_id = snapshot
        .assets
        .iter()
        .find(|a| a.path == "assets/clips/bend.acaciadata")
        .unwrap()
        .id
        .clone();

    let world = acacia_ecs::World::new();
    let entity_to_node = HashMap::new();
    let proj = Ortho2DProj;
    let ctx = WorldViewContext {
        world: &world,
        info: WorldViewInfo {
            width: 200,
            height: 200,
            scale_factor: 1.0,
            surface: WorldViewSurface::Editor,
            view_mode: ViewportViewMode::D2,
            navigation_overlay_visible: false,
            palette: ViewportPalette::from_theme(),
        },
        selection: &[],
        entity_to_node: &entity_to_node,
        projection: &proj,
    };

    let mut ext = SkeletonPicking2D::new();
    ext.set_overlay_state(SkeletonViewportOverlayState2D {
        selected_bone: Some(1),
        show_mesh_wireframe: true,
        gizmo_target: None,
        stroke_mode: Some(SkeletonStrokeMode2D::WeightBrush {
            skin_asset_id: skin_id.clone(),
            slot: 0,
            attachment: "chest".into(),
            bone_index: 1,
            radius: 25.0,
            strength: 0.6,
        }),
    });

    // Cancelled stroke must emit zero gestures and zero undo entries.
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [100.0, 100.0],
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Drag,
                position: [104.0, 100.0],
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Cancel,
                position: [104.0, 100.0],
            }
        ),
        WorldViewPointerOutcome::Ignored
    );
    assert!(!ext.has_active_stroke());

    // Multi-move weight-brush stroke: Press + 3 Drags all return Captured (no gesture),
    // and Release emits ONE coalesced gesture -> ONE undo entry!
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [100.0, 100.0],
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    for x in [105.0, 110.0, 115.0] {
        assert_eq!(
            ext.pointer(
                &ctx,
                WorldViewPointer {
                    phase: WorldViewPointerPhase::Drag,
                    position: [x, 100.0],
                }
            ),
            WorldViewPointerOutcome::Captured
        );
    }
    let WorldViewPointerOutcome::Gesture(weight_gesture) = ext.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Release,
            position: [120.0, 100.0],
        },
    ) else {
        panic!("expected single coalesced weight gesture on pointer Release");
    };
    assert_eq!(weight_gesture.payload["samples"].as_array().unwrap().len(), 5);
    let w_res = gestures::apply_viewport_gesture(&mut session, &weight_gesture.payload);
    assert!(w_res.is_success(), "weight gesture failed: {w_res:?}");

    let painted_skin = std::fs::read_to_string(root.join("assets/skins/armor.acaciadata")).unwrap();
    assert!(painted_skin.contains("weighted"));
    assert!(painted_skin.contains("bone = 1"));

    // ONE single `session.undo()` reverts the entire 5-dab stroke back to `skin_toml`!
    assert!(session.undo().is_success());
    assert_eq!(
        std::fs::read_to_string(root.join("assets/skins/armor.acaciadata")).unwrap(),
        skin_toml
    );

    // Same single-undo-per-stroke guarantee for FFD vertex dragging.
    ext.set_overlay_state(SkeletonViewportOverlayState2D {
        selected_bone: None,
        show_mesh_wireframe: true,
        gizmo_target: None,
        stroke_mode: Some(SkeletonStrokeMode2D::FfdDrag {
            clip_asset_id: clip_id,
            slot: 0,
            attachment: "chest".into(),
            key_time: 0.5,
            vertex_index: 2,
            start_screen: Vec2::ZERO,
            pixels_per_unit: 10.0,
        }),
    });
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [50.0, 50.0],
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    for px in [55.0, 62.0, 70.0] {
        assert_eq!(
            ext.pointer(
                &ctx,
                WorldViewPointer {
                    phase: WorldViewPointerPhase::Drag,
                    position: [px, 40.0],
                }
            ),
            WorldViewPointerOutcome::Captured
        );
    }
    let WorldViewPointerOutcome::Gesture(ffd_gesture) = ext.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Release,
            position: [80.0, 30.0],
        },
    ) else {
        panic!("expected single coalesced FFD gesture on pointer Release");
    };
    assert!(gestures::apply_viewport_gesture(&mut session, &ffd_gesture.payload).is_success());
    let edited_clip = std::fs::read_to_string(root.join("assets/clips/bend.acaciadata")).unwrap();
    assert!(edited_clip.contains("kind = \"deform\""));

    // ONE single `session.undo()` reverts the entire multi-move FFD drag back to `clip_toml`!
    assert!(session.undo().is_success());
    assert_eq!(
        std::fs::read_to_string(root.join("assets/clips/bend.acaciadata")).unwrap(),
        clip_toml
    );
}

#[test]
fn async_mesh_baker_runs_off_thread_wakes_caller_and_commits_single_undo_step() {
    struct CountWake {
        wakes: AtomicUsize,
        notify: std::sync::Condvar,
        done: std::sync::Mutex<bool>,
    }
    impl Wake for CountWake {
        fn wake(self: Arc<Self>) {
            self.wakes.fetch_add(1, Ordering::SeqCst);
            *self.done.lock().unwrap() = true;
            self.notify.notify_all();
        }
    }

    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let mut session = open_test_animation2d_session(&root);

    let skin_toml = "\
type = \"acacia.animation2d.skin2d\"
schema = \"acacia.skin_2d\"
version = 0
name = \"hero_skin\"
";
    let png = tiny_test_png();
    session
        .edit_context()
        .project::<(), EditorProjectError>(|svc, state| {
            create_unimported_project_asset(svc, state, "assets/torso.png", &png)?;
            create_unimported_project_asset(svc, state, "assets/skins/hero_skin.acaciadata", skin_toml.as_bytes())?;
            import_project_asset(svc, state, "assets/torso.png", true)?;
            import_project_asset(svc, state, "assets/skins/hero_skin.acaciadata", true)?;
            Ok(())
        })
        .unwrap();
    let skin_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/skins/hero_skin.acaciadata")
        .unwrap()
        .id
        .clone();

    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 6..26u32 {
        for x in 8..24u32 {
            rgba[((y * 32 + x) * 4 + 3) as usize] = 255;
        }
    }

    let counter = Arc::new(CountWake {
        wakes: AtomicUsize::new(0),
        notify: std::sync::Condvar::new(),
        done: std::sync::Mutex::new(false),
    });
    let worker = MeshBakeWorker2D::spawn_bounded();
    let slot = worker
        .enqueue_into_slot(
            MeshBakeJobRequest2D {
                skin_asset_id: skin_id.clone(),
                slot: 0,
                attachment_name: "torso".into(),
                sprite_ref: "assets/torso.png".into(),
                rgba,
                width: 32,
                height: 32,
                options: SpriteMeshBakeOptions {
                    pixels_per_unit: 16.0,
                    interior_grid_spacing: 8.0,
                    ..SpriteMeshBakeOptions::default()
                },
                bones: vec![
                    BoneSegment2D {
                        bone_index: 0,
                        start: Vec2::new(0.0, -0.5),
                        end: Vec2::new(0.0, 0.0),
                        radius: 0.6,
                    },
                    BoneSegment2D {
                        bone_index: 1,
                        start: Vec2::new(0.0, 0.0),
                        end: Vec2::new(0.0, 0.5),
                        radius: 0.6,
                    },
                ],
                bone_world_affines: vec![Affine2::IDENTITY, Affine2::from_translation(Vec2::new(0.0, 0.25))],
                max_influences: 2,
            },
            Waker::from(Arc::clone(&counter)),
        )
        .expect("enqueue off-thread bake");

    {
        let mut guard = counter.done.lock().unwrap();
        while !*guard {
            let (next_guard, timeout) = counter
                .notify
                .wait_timeout(guard, std::time::Duration::from_secs(5))
                .unwrap();
            guard = next_guard;
            assert!(!timeout.timed_out(), "background mesh baker must wake waker");
        }
    }
    assert_eq!(counter.wakes.load(Ordering::SeqCst), 1);

    let outcome = slot
        .lock()
        .unwrap()
        .take()
        .expect("completed bake result")
        .expect("valid off-thread bake");
    assert!(
        apply_baked_mesh_to_skin_2d(
            &mut session,
            &outcome.skin_asset_id,
            outcome.slot,
            &outcome.attachment_name,
            &outcome.sprite_ref,
            &outcome.baked,
            &outcome.influences,
            &outcome.bind_positions,
        )
        .is_success()
    );
    let baked_disk = std::fs::read_to_string(root.join("assets/skins/hero_skin.acaciadata")).unwrap();
    assert!(baked_disk.contains("kind = \"mesh\""));
    assert!(baked_disk.contains("kind = \"weighted\""));

    assert!(session.undo().is_success());
    assert_eq!(
        std::fs::read_to_string(root.join("assets/skins/hero_skin.acaciadata")).unwrap(),
        skin_toml
    );
}

#[cfg(feature = "shell")]
#[test]
fn submit_skin_mesh_bake_commits_onto_session_thread_without_blocking_it() {
    use acacia_editor_host::session_thread::SessionThread;

    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let skin_toml = "\
type = \"acacia.animation2d.skin2d\"
schema = \"acacia.skin_2d\"
version = 0
name = \"threaded_skin\"
";
    let mut session = open_test_animation2d_session(&root);
    let png = tiny_test_png();
    session
        .edit_context()
        .project::<(), EditorProjectError>(|svc, state| {
            create_unimported_project_asset(svc, state, "assets/quad.png", &png)?;
            create_unimported_project_asset(
                svc,
                state,
                "assets/skins/threaded_skin.acaciadata",
                skin_toml.as_bytes(),
            )?;
            import_project_asset(svc, state, "assets/quad.png", true)?;
            import_project_asset(svc, state, "assets/skins/threaded_skin.acaciadata", true)?;
            Ok(())
        })
        .unwrap();
    let skin_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/skins/threaded_skin.acaciadata")
        .unwrap()
        .id
        .clone();

    let thread = SessionThread::spawn(move || session).expect("spawn session thread");
    let handle = thread.handle().clone();
    let observed = handle.observe_commands();

    let mut rgba = vec![0u8; 24 * 24 * 4];
    for y in 4..20u32 {
        for x in 4..20u32 {
            rgba[((y * 24 + x) * 4 + 3) as usize] = 255;
        }
    }

    submit_skin_mesh_bake(
        &handle,
        MeshBakeJobRequest2D {
            skin_asset_id: skin_id,
            slot: 0,
            attachment_name: "quad".into(),
            sprite_ref: "assets/quad.png".into(),
            rgba,
            width: 24,
            height: 24,
            options: SpriteMeshBakeOptions {
                pixels_per_unit: 16.0,
                interior_grid_spacing: 8.0,
                ..SpriteMeshBakeOptions::default()
            },
            bones: vec![BoneSegment2D {
                bone_index: 0,
                start: Vec2::new(0.0, -0.5),
                end: Vec2::new(0.0, 0.5),
                radius: 1.0,
            }],
            bone_world_affines: vec![Affine2::IDENTITY],
            max_influences: 1,
        },
    )
    .expect("submit async mesh bake");

    let cmd_result = observed
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("async mesh bake must wake session thread and deliver command result");
    assert!(cmd_result.is_success(), "expected bake commit success: {cmd_result:?}");
    let disk = std::fs::read_to_string(root.join("assets/skins/threaded_skin.acaciadata")).unwrap();
    assert!(disk.contains("kind = \"mesh\""));

    let undo_res = handle.command(|s| s.undo()).expect("session thread running");
    assert!(undo_res.is_success());
    assert_eq!(
        std::fs::read_to_string(root.join("assets/skins/threaded_skin.acaciadata")).unwrap(),
        skin_toml
    );
}
