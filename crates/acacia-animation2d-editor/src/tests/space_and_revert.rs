use acacia_core::engine::ToGlam;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::io::Cursor;
use std::sync::Arc;

use acacia_animation2d::skeleton::{
    ResolvedAttachment2D, Skeleton2D, SkeletonPose2D, Skin2D, decode_skeleton_2d, decode_skin_2d,
};
use acacia_animation2d::tracks::{AnimationClip2D, StoredAnimationClip2D, Timeline2D, decode_animation_clip_2d};
use acacia_animation2d_import::BakedSpriteMesh2D;
use acacia_asset::ProjectImportStore;
use acacia_binary::typed_payload;
use acacia_core::{Asset, AssetId, Entity, SkinInfluence, SkinInfluences, Vector2};
use acacia_ecs::{Transform2D, World, WorldTransform2D};
use acacia_editor::project::{EditorProjectError, create_unimported_project_asset, import_project_asset};
use acacia_editor::session::EditorSession;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewGizmoPhase, WorldViewInfo, WorldViewPointer,
    WorldViewPointerOutcome, WorldViewPointerPhase, WorldViewProjection, WorldViewSurface,
};
use acacia_editor_theme::viewport::ViewportPalette;
use glam::{Affine2, Vec2, Vec3};

use super::*;
use crate::overlay_state::{SkeletonAuthoringTarget2D, SkeletonStrokeMode2D, SkeletonViewportOverlayState2D};
use crate::world_view::SkeletonPicking2D;

/// Orthographic 2D projection mapping world `[-200, 300] x [-200, 300]` onto `500 x 500` px (`1 px = 1 world unit`).
struct WideOrtho2DProj;

impl WorldViewProjection for WideOrtho2DProj {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        Some([-200.0, -200.0, 300.0, 300.0])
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
        Some([world.x + 200.0, 300.0 - world.y])
    }
}

fn world_to_screen(pt: Vec2) -> [f32; 2] {
    [pt.x + 200.0, 300.0 - pt.y]
}

fn tiny_png_bytes() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 255]));
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

struct RigFixture {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    session: EditorSession,
    skel_id: String,
    skin_id: String,
    clip_id: String,
    node_id: String,
    node_affine: Affine2,
    world: World,
    entity_to_node: HashMap<Entity, String>,
}

impl RigFixture {
    fn new(weighted_initial: bool) -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("test-project.acaprj"),
            "[engine.packages]\nenabled = [\"acacia-animation2d\"]\n",
        )
        .unwrap();
        let mut session = EditorSession::open_project(&root, None).unwrap().0;

        // Bone 0 ("root"): offset [20, 10], rotated +90 deg, scaled [2, 1].
        // Bone 1 ("child", parent = 0): offset [15, 5], rotated -45 deg.
        // Slot 0 is on bone 0; Slot 1 ("blade") is on bone 1 (NOT bone 0!).
        let skel_toml = format!(
            "\
type = \"acacia.animation2d.skeleton2d\"
schema = \"acacia.skeleton_2d\"
version = 0
name = \"hero\"

[[bones]]
name = \"root\"
length = 10.0
[bones.setup]
position = [20.0, 10.0]
rotation = {FRAC_PI_2}
scale = [2.0, 1.0]

[[bones]]
name = \"child\"
parent = 0
length = 8.0
[bones.setup]
position = [15.0, 5.0]
rotation = -{FRAC_PI_4}
scale = [1.0, 1.0]

[[slots]]
name = \"filler\"
bone = 0

[[slots]]
name = \"blade\"
bone = 1
"
        );

        let vertices_block = if weighted_initial {
            let b0_aff = Affine2::from_scale_angle_translation(Vec2::new(2.0, 1.0), FRAC_PI_2, Vec2::new(20.0, 10.0));
            let b1_local = Affine2::from_scale_angle_translation(Vec2::ONE, -FRAC_PI_4, Vec2::new(15.0, 5.0));
            let b1_aff = Affine2::from_mat2_translation(
                b0_aff.matrix2 * b1_local.matrix2,
                b0_aff.transform_point2(Vec2::new(15.0, 5.0)),
            );
            let v0_b1 = Vec2::new(10.0, 0.0);
            let v0_skel = b1_aff.transform_point2(v0_b1);
            let v0_b0 = b0_aff.inverse().transform_point2(v0_skel);
            format!(
                "\
[entries.attachment.vertices]
kind = \"weighted\"
vertices = [
  [{{ bone = 0, position = [{}, {}], weight = 0.6 }}, {{ bone = 1, position = [10.0, 0.0], weight = 0.4 }}],
  [{{ bone = 1, position = [0.0, 10.0], weight = 1.0 }}],
  [{{ bone = 1, position = [-10.0, 0.0], weight = 1.0 }}],
]
",
                v0_b0.x, v0_b0.y
            )
        } else {
            "\
[entries.attachment.vertices]
kind = \"local\"
points = [[10, 0], [0, 10], [-10, 0]]
"
            .to_owned()
        };

        let skin_toml = format!(
            "\
type = \"acacia.animation2d.skin2d\"
schema = \"acacia.skin_2d\"
version = 0
name = \"blade_skin\"
skeleton = \"project://assets/rigs/hero.acaciadata\"

[[entries]]
slot = 1
name = \"blade_mesh\"
[entries.attachment]
kind = \"mesh\"
sprite = \"project://assets/sprites/part.png\"
uvs = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
indices = [0, 1, 2]
hull_vertex_count = 3
{vertices_block}"
        );

        let clip_toml = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"slash\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 1.0
";

        let png = tiny_png_bytes();
        session
            .edit_context()
            .project::<(), EditorProjectError>(|svc, state| {
                create_unimported_project_asset(svc, state, "assets/sprites/part.png", &png)?;
                create_unimported_project_asset(svc, state, "assets/rigs/hero.acaciadata", skel_toml.as_bytes())?;
                create_unimported_project_asset(
                    svc,
                    state,
                    "assets/skins/blade_skin.acaciadata",
                    skin_toml.as_bytes(),
                )?;
                create_unimported_project_asset(svc, state, "assets/clips/slash.acaciadata", clip_toml.as_bytes())?;
                import_project_asset(svc, state, "assets/sprites/part.png", true)?;
                import_project_asset(svc, state, "assets/rigs/hero.acaciadata", true)?;
                import_project_asset(svc, state, "assets/skins/blade_skin.acaciadata", true)?;
                import_project_asset(svc, state, "assets/clips/slash.acaciadata", true)?;
                Ok(())
            })
            .unwrap();

        let snap = session.snapshot();
        let id_of = |path: &str| snap.assets.iter().find(|a| a.path == path).unwrap().id.clone();
        let skel_id = id_of("assets/rigs/hero.acaciadata");
        let skin_id = id_of("assets/skins/blade_skin.acaciadata");
        let clip_id = id_of("assets/clips/slash.acaciadata");

        let node_id = "node-hero".to_owned();
        let node_affine =
            Affine2::from_scale_angle_translation(Vec2::new(2.0, 2.0), FRAC_PI_4, Vec2::new(100.0, -50.0));
        let mut world = World::new();
        world.register_component::<Transform2D>("Transform2D");
        world.register_component::<WorldTransform2D>("WorldTransform2D");
        let entity = world.spawn();
        let local_t = Transform2D::identity()
            .with_local_position(Vector2::new(100.0, -50.0))
            .with_local_rotation(FRAC_PI_4)
            .with_local_scale(Vector2::new(2.0, 2.0));
        world.add_component(entity, local_t);
        world.propagate_transforms_2d();
        let mut entity_to_node = HashMap::new();
        entity_to_node.insert(entity, node_id.clone());

        Self {
            _temp: temp,
            root,
            session,
            skel_id,
            skin_id,
            clip_id,
            node_id,
            node_affine,
            world,
            entity_to_node,
        }
    }

    fn read_imported_skeleton(&mut self) -> Skeleton2D {
        let id: AssetId = self.skel_id.parse().unwrap();
        self.session
            .edit_context()
            .project::<_, EditorProjectError>(|svc, state| {
                let store = ProjectImportStore::open(state.project_path()).unwrap();
                let bytes = store.read_output(svc.target(), id).unwrap().unwrap();
                Ok(decode_skeleton_2d(&bytes).unwrap())
            })
            .unwrap()
    }

    fn read_imported_skin(&mut self) -> Skin2D {
        let id: AssetId = self.skin_id.parse().unwrap();
        self.session
            .edit_context()
            .project::<_, EditorProjectError>(|svc, state| {
                let store = ProjectImportStore::open(state.project_path()).unwrap();
                let bytes = store.read_output(svc.target(), id).unwrap().unwrap();
                Ok(decode_skin_2d(&bytes).unwrap())
            })
            .unwrap()
    }

    fn read_imported_clip(&mut self) -> (AnimationClip2D, StoredAnimationClip2D) {
        let id: AssetId = self.clip_id.parse().unwrap();
        self.session
            .edit_context()
            .project::<_, EditorProjectError>(|svc, state| {
                let store = ProjectImportStore::open(state.project_path()).unwrap();
                let bytes = store.read_output(svc.target(), id).unwrap().unwrap();
                let clip = decode_animation_clip_2d(&bytes).unwrap();
                let stored: StoredAnimationClip2D = typed_payload::decode(AnimationClip2D::TYPE_NAME, &bytes).unwrap();
                Ok((clip, stored))
            })
            .unwrap()
    }

    fn setup_world_vertices(&mut self) -> Vec<Vec2> {
        let skel = self.read_imported_skeleton();
        let skin = self.read_imported_skin();
        let pose = SkeletonPose2D::new(&skel);
        let entry = acacia_animation2d::engine::skin_entries(&skin)
            .iter()
            .find(|e| e.key.slot == 1 && e.key.name == "blade_mesh")
            .unwrap();
        let ResolvedAttachment2D::Mesh { vertices, .. } = &entry.attachment else {
            panic!("expected mesh attachment");
        };
        let mut skel_pts = Vec::new();
        pose.deform_vertices(1, vertices, None, &mut skel_pts);
        skel_pts
            .into_iter()
            .map(|p| self.node_affine.transform_point2(p))
            .collect()
    }
}

#[test]
fn local_to_weighted_upgrade_preserves_integer_coords_binds_slot_bone_and_keeps_setup_pose() {
    let mut fix = RigFixture::new(false);
    let before_world_verts = fix.setup_world_vertices();
    assert_eq!(before_world_verts.len(), 3);
    assert!((before_world_verts[0] - before_world_verts[2]).length() > 20.0);

    let proj = WideOrtho2DProj;
    let selection = [fix.node_id.clone()];
    let ctx = WorldViewContext {
        world: &fix.world,
        info: WorldViewInfo {
            width: 500,
            height: 500,
            scale_factor: 1.0,
            surface: WorldViewSurface::Editor,
            view_mode: ViewportViewMode::D2,
            navigation_overlay_visible: false,
            palette: ViewportPalette::from_theme(),
        },
        selection: &selection,
        entity_to_node: &fix.entity_to_node,
        projection: &proj,
    };

    let mut ext = SkeletonPicking2D::new();
    ext.set_overlay_state(SkeletonViewportOverlayState2D {
        node_id: fix.node_id.clone(),
        selected_bone: Some(0),
        show_mesh_wireframe: true,
        gizmo_target: None,
        stroke_mode: Some(SkeletonStrokeMode2D::WeightBrush {
            node_id: fix.node_id.clone(),
            skin_asset_id: fix.skin_id.clone(),
            slot: 1,
            attachment: "blade_mesh".into(),
            bone_index: 0,
            radius: 4.0,
            strength: 0.5,
        }),
    });

    let v0_screen = world_to_screen(before_world_verts[0]);
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: v0_screen,
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    let WorldViewPointerOutcome::Gesture(gesture) = ext.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Release,
            position: v0_screen,
        },
    ) else {
        panic!("expected weight stroke gesture");
    };
    let res = gestures::apply_viewport_gesture(&mut fix.session, &gesture.payload);
    assert!(res.is_success(), "weight paint failed: {res:?}");

    let skin = fix.read_imported_skin();
    let entry = acacia_animation2d::engine::skin_entries(&skin)
        .iter()
        .find(|e| e.key.slot == 1 && e.key.name == "blade_mesh")
        .unwrap();
    let ResolvedAttachment2D::Mesh {
        vertices:
            acacia_animation2d::skeleton::VertexVertices2D::Weighted {
                influences,
                bind_positions,
            },
        ..
    } = &entry.attachment
    else {
        panic!("expected upgraded weighted mesh");
    };

    let v0_inf = influences.vertex(0).unwrap();
    assert_eq!(
        v0_inf.len(),
        2,
        "vertex 0 at world dab must gain bone 0 alongside slot_bone 1, got {v0_inf:?}"
    );
    assert!(v0_inf.iter().any(|i| i.joint == 0));
    assert!(v0_inf.iter().any(|i| i.joint == 1));

    let v2_inf = influences.vertex(2).unwrap();
    assert_eq!(v2_inf.len(), 1);
    assert_eq!(
        v2_inf[0].joint, 1,
        "local->weighted upgrade must bind to slot_bone (1), not bone 0"
    );
    let v2_cursor = influences.vertex(0).unwrap().len() + influences.vertex(1).unwrap().len();
    assert!(
        (bind_positions[v2_cursor].to_glam() - Vec2::new(-10.0, 0.0)).length() < 1e-4,
        "integer coordinates [-10, 0] must be preserved, got {:?}",
        bind_positions[v2_cursor]
    );

    let after_world_verts = fix.setup_world_vertices();
    for (idx, (before, after)) in before_world_verts.iter().zip(after_world_verts.iter()).enumerate() {
        assert!(
            (*after - *before).length() < 1e-3,
            "vertex {idx} jumped in setup pose after weight paint: before={before:?}, after={after:?}"
        );
    }
}

#[test]
fn bone_setup_gizmo_drag_converts_world_to_parent_bone_local_space() {
    let mut fix = RigFixture::new(false);
    let proj = WideOrtho2DProj;
    let selection = [fix.node_id.clone()];
    let ctx = WorldViewContext {
        world: &fix.world,
        info: WorldViewInfo {
            width: 500,
            height: 500,
            scale_factor: 1.0,
            surface: WorldViewSurface::Editor,
            view_mode: ViewportViewMode::D2,
            navigation_overlay_visible: false,
            palette: ViewportPalette::from_theme(),
        },
        selection: &selection,
        entity_to_node: &fix.entity_to_node,
        projection: &proj,
    };

    let target_world = Vec2::new(65.0, 35.0);
    let mut ext = SkeletonPicking2D::new();
    ext.set_overlay_state(SkeletonViewportOverlayState2D {
        node_id: fix.node_id.clone(),
        selected_bone: Some(1),
        show_mesh_wireframe: false,
        gizmo_target: Some(SkeletonAuthoringTarget2D::BoneSetup {
            node_id: fix.node_id.clone(),
            skeleton_asset_id: fix.skel_id.clone(),
            bone_index: 1,
            world_pos: Vec2::ZERO,
        }),
        stroke_mode: None,
    });

    let WorldViewPointerOutcome::Gesture(gesture) = ext.gizmo_moved(
        &ctx,
        WorldViewGizmoPhase::Release,
        Vec3::new(target_world.x, target_world.y, 0.0),
    ) else {
        panic!("expected bone setup gesture");
    };
    let res = gestures::apply_viewport_gesture(&mut fix.session, &gesture.payload);
    assert!(res.is_success(), "bone setup gesture failed: {res:?}");

    let skel = fix.read_imported_skeleton();
    let pose = SkeletonPose2D::new(&skel);
    let actual_world = fix
        .node_affine
        .transform_point2(pose.bone_world_affine(1).unwrap().translation);
    assert!(
        (actual_world - target_world).length() < 1e-3,
        "child bone 1 must land at dragged world target {target_world:?}, got {actual_world:?}"
    );
}

#[test]
fn ffd_weighted_mesh_gestures_convert_world_delta_to_per_influence_bone_spaces() {
    let mut fix = RigFixture::new(true);
    let base_world_verts = fix.setup_world_vertices();

    let proj = WideOrtho2DProj;
    let selection = [fix.node_id.clone()];
    let ctx = WorldViewContext {
        world: &fix.world,
        info: WorldViewInfo {
            width: 500,
            height: 500,
            scale_factor: 1.0,
            surface: WorldViewSurface::Editor,
            view_mode: ViewportViewMode::D2,
            navigation_overlay_visible: false,
            palette: ViewportPalette::from_theme(),
        },
        selection: &selection,
        entity_to_node: &fix.entity_to_node,
        projection: &proj,
    };

    let world_delta_a = Vec2::new(12.0, -8.0);
    let mut ext = SkeletonPicking2D::new();
    ext.set_overlay_state(SkeletonViewportOverlayState2D {
        node_id: fix.node_id.clone(),
        selected_bone: None,
        show_mesh_wireframe: true,
        gizmo_target: Some(SkeletonAuthoringTarget2D::FfdVertex {
            node_id: fix.node_id.clone(),
            clip_asset_id: fix.clip_id.clone(),
            slot: 1,
            attachment: "blade_mesh".into(),
            key_time: 0.2,
            vertex_index: 0,
            world_pos: base_world_verts[0],
        }),
        stroke_mode: None,
    });
    let target_a = base_world_verts[0] + world_delta_a;
    let WorldViewPointerOutcome::Gesture(g1) = ext.gizmo_moved(
        &ctx,
        WorldViewGizmoPhase::Release,
        Vec3::new(target_a.x, target_a.y, 0.0),
    ) else {
        panic!("expected FfdVertex gizmo gesture");
    };
    assert!(gestures::apply_viewport_gesture(&mut fix.session, &g1.payload).is_success());

    let world_delta_b = Vec2::new(-6.0, 14.0);
    ext.set_overlay_state(SkeletonViewportOverlayState2D {
        node_id: fix.node_id.clone(),
        selected_bone: None,
        show_mesh_wireframe: true,
        gizmo_target: None,
        stroke_mode: Some(SkeletonStrokeMode2D::FfdDrag {
            node_id: fix.node_id.clone(),
            clip_asset_id: fix.clip_id.clone(),
            slot: 1,
            attachment: "blade_mesh".into(),
            key_time: 0.8,
            vertex_index: 1,
            pixels_per_unit: 1.0,
        }),
    });
    let start_s = world_to_screen(base_world_verts[1]);
    let end_s = world_to_screen(base_world_verts[1] + world_delta_b);
    let _ = ext.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Press,
            position: start_s,
        },
    );
    let WorldViewPointerOutcome::Gesture(g2) = ext.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Release,
            position: end_s,
        },
    ) else {
        panic!("expected FfdDrag pointer gesture");
    };
    assert!(gestures::apply_viewport_gesture(&mut fix.session, &g2.payload).is_success());

    let skel = Arc::new(fix.read_imported_skeleton());
    let skin = Arc::new(fix.read_imported_skin());
    let (clip, stored_clip) = fix.read_imported_clip();
    let Some(Timeline2D::Deform(deform_tl)) = stored_clip.timelines.first() else {
        panic!("expected imported DeformTimeline2D");
    };
    assert_eq!(deform_tl.vertex_count, 4);

    let entry = acacia_animation2d::engine::skin_entries(&skin)
        .iter()
        .find(|e| e.key.slot == 1 && e.key.name == "blade_mesh")
        .unwrap();
    let ResolvedAttachment2D::Mesh { vertices, .. } = &entry.attachment else {
        panic!("expected mesh");
    };

    let mut preview = SkeletalClipPreview2D::new(Arc::clone(&skel), Some(Arc::clone(&skin)), Arc::new(clip));
    preview.scrub_to(0.2);
    let mut skel_pts = Vec::new();
    preview
        .pose()
        .deform_vertices(1, vertices, preview.deform_offsets(1, "blade_mesh"), &mut skel_pts);
    let world_at_02: Vec<Vec2> = skel_pts.iter().map(|&p| fix.node_affine.transform_point2(p)).collect();
    assert!(
        (world_at_02[0] - (base_world_verts[0] + world_delta_a)).length() < 1e-2,
        "at t=0.2 vertex 0 must move by exact world_delta_a {world_delta_a:?}, got {:?}",
        world_at_02[0] - base_world_verts[0]
    );
    assert!(
        (world_at_02[1] - base_world_verts[1]).length() < 1e-3,
        "at t=0.2 vertex 1 must remain unmoved"
    );

    preview.scrub_to(0.8);
    preview
        .pose()
        .deform_vertices(1, vertices, preview.deform_offsets(1, "blade_mesh"), &mut skel_pts);
    let world_at_08: Vec<Vec2> = skel_pts.iter().map(|&p| fix.node_affine.transform_point2(p)).collect();
    assert!(
        (world_at_08[1] - (base_world_verts[1] + world_delta_b)).length() < 1e-2,
        "at t=0.8 vertex 1 must move by exact world_delta_b {world_delta_b:?}, got {:?}",
        world_at_08[1] - base_world_verts[1]
    );
}

#[test]
fn ffd_inserts_keys_in_time_order_and_samples_existing_deform_between_keys() {
    let mut fix = RigFixture::new(true);
    let base_world_verts = fix.setup_world_vertices();
    let drag_ffd = |fix: &mut RigFixture, key_time: f32, world_delta: Vec2| {
        let proj = WideOrtho2DProj;
        let selection = [fix.node_id.clone()];
        let ctx = WorldViewContext {
            world: &fix.world,
            info: WorldViewInfo {
                width: 500,
                height: 500,
                scale_factor: 1.0,
                surface: WorldViewSurface::Editor,
                view_mode: ViewportViewMode::D2,
                navigation_overlay_visible: false,
                palette: ViewportPalette::from_theme(),
            },
            selection: &selection,
            entity_to_node: &fix.entity_to_node,
            projection: &proj,
        };
        let mut ext = SkeletonPicking2D::new();
        ext.set_overlay_state(SkeletonViewportOverlayState2D {
            node_id: fix.node_id.clone(),
            selected_bone: None,
            show_mesh_wireframe: false,
            gizmo_target: Some(SkeletonAuthoringTarget2D::FfdVertex {
                node_id: fix.node_id.clone(),
                clip_asset_id: fix.clip_id.clone(),
                slot: 1,
                attachment: "blade_mesh".into(),
                key_time,
                vertex_index: 0,
                world_pos: base_world_verts[0],
            }),
            stroke_mode: None,
        });
        let target = base_world_verts[0] + world_delta;
        let WorldViewPointerOutcome::Gesture(g) =
            ext.gizmo_moved(&ctx, WorldViewGizmoPhase::Release, Vec3::new(target.x, target.y, 0.0))
        else {
            panic!("expected FFD gesture");
        };
        let res = gestures::apply_viewport_gesture(&mut fix.session, &g.payload);
        assert!(res.is_success(), "FFD gesture at t={key_time} failed: {res:?}");
    };

    drag_ffd(&mut fix, 0.0, Vec2::ZERO);
    drag_ffd(&mut fix, 1.0, Vec2::new(20.0, 10.0));
    drag_ffd(&mut fix, 0.5, Vec2::new(0.0, 6.0));

    let skel = Arc::new(fix.read_imported_skeleton());
    let skin = Arc::new(fix.read_imported_skin());
    let (clip, stored_clip) = fix.read_imported_clip();
    let Some(Timeline2D::Deform(deform_tl)) = stored_clip.timelines.first() else {
        panic!("expected imported DeformTimeline2D");
    };
    let times: Vec<f32> = deform_tl.keys.iter().map(|k| k.time).collect();
    assert_eq!(times, vec![0.0, 0.5, 1.0]);

    let entry = acacia_animation2d::engine::skin_entries(&skin)
        .iter()
        .find(|e| e.key.slot == 1 && e.key.name == "blade_mesh")
        .unwrap();
    let ResolvedAttachment2D::Mesh { vertices, .. } = &entry.attachment else {
        panic!("expected mesh");
    };

    let mut preview = SkeletalClipPreview2D::new(Arc::clone(&skel), Some(Arc::clone(&skin)), Arc::new(clip));
    preview.scrub_to(0.5);
    let mut skel_pts = Vec::new();
    preview
        .pose()
        .deform_vertices(1, vertices, preview.deform_offsets(1, "blade_mesh"), &mut skel_pts);
    let v0_world_mid = fix.node_affine.transform_point2(skel_pts[0]);
    let expected_mid = base_world_verts[0] + Vec2::new(10.0, 11.0);
    assert!(
        (v0_world_mid - expected_mid).length() < 1e-2,
        "inserted midpoint FFD key must start from sampled deform (expected {expected_mid:?}, got {v0_world_mid:?})"
    );
}

#[test]
fn changing_influence_layout_refuses_with_clear_error_when_clip_has_deform_timeline() {
    let mut fix = RigFixture::new(false);
    let base_world_verts = fix.setup_world_vertices();

    assert!(
        apply_ffd_vertex_stroke_to_clip_2d(
            &mut fix.session,
            &fix.clip_id,
            1,
            "blade_mesh",
            0.0,
            0,
            Vec2::new(2.0, 3.0),
        )
        .is_success()
    );

    let skin_before = std::fs::read_to_string(fix.root.join("assets/skins/blade_skin.acaciadata")).unwrap();

    let paint_res = paint_skin_2d_weight_stroke(
        &mut fix.session,
        &fix.skin_id,
        1,
        "blade_mesh",
        0,
        &[WeightStrokeDab2D {
            position: base_world_verts[0],
            radius: 500.0,
            strength: 0.5,
        }],
    );
    assert!(
        !paint_res.is_success(),
        "weight paint changing bind_entry_count must be refused when deform timeline exists"
    );
    assert!(
        paint_res.message.contains("slash.acaciadata") || paint_res.message.contains("deform"),
        "error must name the blocking deform clip, got: {}",
        paint_res.message
    );
    assert_eq!(
        std::fs::read_to_string(fix.root.join("assets/skins/blade_skin.acaciadata")).unwrap(),
        skin_before
    );

    let baked = BakedSpriteMesh2D {
        vertices: vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ],
        uvs: vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        hull_vertex_count: 4,
    };
    let influences = SkinInfluences::new(
        vec![1, 1, 1, 1],
        vec![
            SkinInfluence { joint: 1, weight: 1.0 },
            SkinInfluence { joint: 1, weight: 1.0 },
            SkinInfluence { joint: 1, weight: 1.0 },
            SkinInfluence { joint: 1, weight: 1.0 },
        ],
    )
    .unwrap();
    let bake_res = apply_baked_mesh_to_skin_2d(
        &mut fix.session,
        &fix.skin_id,
        1,
        "blade_mesh",
        "project://assets/sprites/part.png",
        &baked,
        &influences,
        &baked.vertices,
    );
    assert!(
        !bake_res.is_success(),
        "mesh bake changing bind_entry_count must be refused when deform timeline exists"
    );
    assert_eq!(
        std::fs::read_to_string(fix.root.join("assets/skins/blade_skin.acaciadata")).unwrap(),
        skin_before
    );
}

#[test]
fn edit_failing_reimport_reverts_toml_on_disk() {
    let mut fix = RigFixture::new(false);
    let skel_path = fix.root.join("assets/rigs/hero.acaciadata");
    let before_disk = std::fs::read_to_string(&skel_path).unwrap();

    let skel_id = fix.skel_id.clone();
    let outcome = fix.session.edit_context().project(|svc, state| {
        super::rewrite_toml_asset_journaled(
            svc,
            state,
            &skel_id,
            &[super::SKELETON_2D_TYPE],
            "Inject invalid field".into(),
            |_, doc| {
                doc["not_a_skeleton_field"] = toml_edit::value("bad");
                Ok(())
            },
        )
    });
    assert!(
        outcome.is_err(),
        "rewrite that fails ProjectImportService must return Err"
    );
    assert_eq!(
        std::fs::read_to_string(&skel_path).unwrap(),
        before_disk,
        "failed import must revert the file on disk instead of keeping broken TOML"
    );
}
