//! GPU pixel tests for [`ShadowCastingMode`] and `receive_shadows`:
//! single-sided plane culling, default-bias TwoSided self-shadow checks across
//! sun/spot/point lights, ShadowsOnly visibility/depth/motion/off-screen
//! casting, runtime mode changes, and forward/deferred receiver tests.

use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_core::{AssetId, Color, Entity, Matrix4x4, ShadowCastingMode, SkinInfluence, SkinInfluences, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuTextureId;
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo};
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_material::{DrawLists, MaterialStore, PbrMaterial};
use acacia_mesh::primitives::{cube_mesh, plane_mesh};
use acacia_render::motion::MOTION;
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, RenderPassEvent};
use acacia_render3d::{
    InstanceSpace, InstancedMeshRenderer, MaterialId, MeshFilter, MeshRenderer, SkinnedMeshRenderer, VisibilityBitset3D,
};
use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, Origin3d, TextureAspect,
};
use glam::{Mat4, Quat, Vec3};

use super::super::{NO_EXTRA, SIZE, loaded, pixel, render, world_space_app};
use super::{FACE, FORWARD, face_view, sun, white};

mod point_winding;
mod receive;

pub(super) fn near(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

pub(super) fn rgba_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

pub(super) fn receiver_entity(app: &App) -> Entity {
    let mut found = None;
    app.world
        .query_each::<(Entity, &WorldTransform3D, &MeshRenderer), acacia_ecs::Active, ()>(|(entity, transform, _)| {
            if (transform.position().to_glam() - Vec3::new(-16.0, 0.0, 10.0)).length() < 0.01 {
                found = Some(entity);
            }
        });
    found.expect("world_space_app receiver box exists")
}

pub(super) fn spawn_plane_caster(
    app: &mut App,
    position: Vec3,
    rotation: Quat,
    size: f32,
    mode: ShadowCastingMode,
) -> Entity {
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(material, white());
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
    );
    app.world.add_component(
        entity,
        MeshRenderer::default()
            .with_material(material.into())
            .with_shadow_casting_mode(mode),
    );
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rotation.to_script())
            .with_local_scale(Vector3::splat(size))
            .to_world(),
    );
    entity
}

fn draw_lists_contain(draw_lists: &DrawLists, entity: Entity) -> bool {
    let idx = entity.index();
    let in_builtin = [
        &draw_lists.gbuffer,
        &draw_lists.forward_pbr,
        &draw_lists.unlit,
        &draw_lists.lit,
        &draw_lists.stylized,
        &draw_lists.transmissive,
        &draw_lists.transparent,
    ]
    .into_iter()
    .flatten()
    .any(|cmd| cmd.entity_index == idx);
    let in_authored = draw_lists.authored_opaque.iter().any(|cmd| cmd.entity.index() == idx);
    in_builtin || in_authored
}

fn attach_identity_skin(app: &mut App, entity: Entity) {
    let count = acacia_render3d::engine::mesh_filter_handle(&app.world.get_component::<MeshFilter>(entity).unwrap())
        .get()
        .unwrap()
        .vertex_count();
    let mut skin = SkinnedMeshRenderer::default();
    skin.set_skinning(
        vec![Matrix4x4::IDENTITY],
        SkinInfluences::new(vec![1; count], vec![SkinInfluence::new(0, 1.0); count]).unwrap(),
    );
    app.world.add_component(entity, skin);
}

#[test]
fn single_sided_plane_shadow_culling_follows_on_shadows_only_and_two_sided_by_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The sun travels along (+1, 0, -1), so light comes from (-1, 0, +1).
    let toward_light = Vec3::new(-1.0, 0.0, 1.0).normalize();
    let away_from_light = -toward_light;
    let front_facing_light = Quat::from_rotation_arc(Vec3::Y, toward_light);
    let back_facing_light = Quat::from_rotation_arc(Vec3::Y, away_from_light);

    for extra in [NO_EXTRA, FORWARD] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
        face_view(&mut app, camera, 120.0);
        sun(&mut app);
        let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(lit[1] >= 128, "unoccluded receiver must be lit: {lit:?}");

        // Front faces the light: Front-face culling drops it under On and
        // ShadowsOnly; TwoSided disables culling so it casts a shadow.
        let caster = spawn_plane_caster(
            &mut app,
            FACE + Vec3::new(-20.0, 0.0, 20.0),
            front_facing_light,
            16.0,
            ShadowCastingMode::On,
        );
        let front_on = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(front_on, lit, 4),
            "front-facing plane under On must not shadow (Face::Front culls it): got {front_on:?}, lit {lit:?}"
        );

        app.world
            .get_component_mut::<MeshRenderer>(caster)
            .unwrap()
            .set_shadow_casting_mode(ShadowCastingMode::ShadowsOnly);
        let front_shadows_only = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(front_shadows_only, lit, 4),
            "front-facing plane under ShadowsOnly culls like On: got {front_shadows_only:?}, lit {lit:?}"
        );

        app.world
            .get_component_mut::<MeshRenderer>(caster)
            .unwrap()
            .set_shadow_casting_mode(ShadowCastingMode::TwoSided);
        let front_two_sided = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            lit[1] >= front_two_sided[1].saturating_add(64),
            "front-facing plane under TwoSided must cast a shadow: got {front_two_sided:?}, lit {lit:?}"
        );

        // Runtime switch back to On restores the lit receiver, then back to TwoSided shadows again.
        app.world
            .get_component_mut::<MeshRenderer>(caster)
            .unwrap()
            .set_shadow_casting_mode(ShadowCastingMode::On);
        let front_back_to_on = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(front_back_to_on, lit, 4),
            "runtime TwoSided -> On must stop shadowing front-facing plane: got {front_back_to_on:?}, lit {lit:?}"
        );

        // Flip the plane so its BACK faces the light: On, ShadowsOnly, and TwoSided all cast.
        *app.world.get_component_mut::<WorldTransform3D>(caster).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(-20.0, 0.0, 20.0)).to_script())
            .with_local_rotation(back_facing_light.to_script())
            .with_local_scale(Vector3::splat(16.0))
            .to_world();
        for mode in [
            ShadowCastingMode::On,
            ShadowCastingMode::ShadowsOnly,
            ShadowCastingMode::TwoSided,
        ] {
            app.world
                .get_component_mut::<MeshRenderer>(caster)
                .unwrap()
                .set_shadow_casting_mode(mode);
            let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= shadowed[1].saturating_add(64),
                "back-facing plane under {mode:?} must cast a shadow: got {shadowed:?}, lit {lit:?}"
            );
        }

        // Runtime switch to Off clears the shadow.
        app.world
            .get_component_mut::<MeshRenderer>(caster)
            .unwrap()
            .set_shadow_casting_mode(ShadowCastingMode::Off);
        let back_off = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(back_off, lit, 4),
            "back-facing plane switched to Off must stop casting: got {back_off:?}, lit {lit:?}"
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum LightKind {
    Sun,
    Spot,
    Point,
}

#[derive(Clone, Copy, Debug)]
enum ReceiverShape {
    ClosedCube,
    SingleSidedPlane,
}

#[test]
fn two_sided_lit_closed_mesh_and_plane_do_not_self_shadow_at_default_bias() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [NO_EXTRA, FORWARD] {
        for shape in [ReceiverShape::ClosedCube, ReceiverShape::SingleSidedPlane] {
            for light_kind in [LightKind::Sun, LightKind::Spot, LightKind::Point] {
                let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
                // Keep ShadowConfig::default() bias untouched.
                face_view(&mut app, camera, 12.0);
                let receiver = receiver_entity(&app);
                if matches!(shape, ReceiverShape::SingleSidedPlane) {
                    // Replace the cube with a single-sided plane at FACE whose
                    // front normal (+Y rotated by +PI/2 around X = +Z) faces both
                    // the light and the camera.
                    app.world.add_component(
                        receiver,
                        acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
                    );
                    *app.world.get_component_mut::<WorldTransform3D>(receiver).unwrap() =
                        acacia_ecs::Transform3D::identity()
                            .with_local_position(FACE.to_script())
                            .with_local_rotation(Quat::from_rotation_x(FRAC_PI_2).to_script())
                            .with_local_scale(Vector3::splat(32.0))
                            .to_world();
                }

                let light = app.world.spawn();
                match light_kind {
                    LightKind::Sun => {
                        app.world.add_component(
                            light,
                            DirectionalLight3D::default()
                                .with_intensity(2.0)
                                .unwrap()
                                .with_casts_shadows(true),
                        );
                        app.world.add_component(
                            light,
                            acacia_ecs::Transform3D::identity()
                                .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4).to_script())
                                .to_world(),
                        );
                    }
                    LightKind::Spot => {
                        app.world.add_component(
                            light,
                            SpotLight3D::default()
                                .with_intensity(4000.0)
                                .unwrap()
                                .with_range(40.0)
                                .unwrap()
                                .with_casts_shadows(true),
                        );
                        app.world.add_component(
                            light,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
                                .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4).to_script())
                                .to_world(),
                        );
                    }
                    LightKind::Point => {
                        app.world.add_component(
                            light,
                            PointLight3D::default()
                                .with_intensity(4000.0)
                                .unwrap()
                                .with_range(40.0)
                                .unwrap()
                                .with_casts_shadows(true),
                        );
                        app.world.add_component(
                            light,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
                                .to_world(),
                        );
                    }
                }

                app.world
                    .get_component_mut::<MeshRenderer>(receiver)
                    .unwrap()
                    .set_shadow_casting_mode(ShadowCastingMode::Off);
                let ref_frame = render(&mut app, &target, &gpu);
                let ref_center = pixel(&ref_frame, SIZE / 2);
                assert!(
                    ref_center[1] >= 128,
                    "{shape:?} under {light_kind:?}: reference Off must be lit, got {ref_center:?}"
                );

                app.world
                    .get_component_mut::<MeshRenderer>(receiver)
                    .unwrap()
                    .set_shadow_casting_mode(ShadowCastingMode::TwoSided);
                let two_sided_frame = render(&mut app, &target, &gpu);

                // Sample a 5x5 grid across the lit face to catch any texel-boundary shadow acne.
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        let x = (SIZE as i32 / 2 + dx * 4) as u32;
                        let y = (SIZE as i32 / 2 + dy * 4) as u32;
                        let expected = rgba_at(&ref_frame, x, y);
                        let actual = rgba_at(&two_sided_frame, x, y);
                        assert!(
                            near(actual, expected, 4),
                            "{shape:?} under {light_kind:?} self-shadowed at ({x},{y}) under default bias: \
                             TwoSided={actual:?}, Off={expected:?}"
                        );
                    }
                }
            }
        }
    }
}

struct MotionProbeFeature {
    motion_texture: Arc<Mutex<Option<GpuTextureId>>>,
}

impl acacia_render::engine::NativeRenderFeature for MotionProbeFeature {}

impl AcaciaRenderFeature for MotionProbeFeature {
    fn id(&self) -> &'static str {
        "test::motion_probe"
    }

    fn name(&self) -> &str {
        "Motion Probe"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterOpaques)
    }

    fn order(&self) -> i32 {
        100
    }

    fn reads_motion(&self) -> bool {
        true
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let target = Arc::clone(&self.motion_texture);
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            if !graph.has_resource(MOTION) {
                return;
            }
            graph.keep_texture(MOTION);
            graph.add_compute_pass("observe_motion", move |builder| {
                let motion_id = builder.read(MOTION);
                builder.keep();
                builder.set_compute_execute(move |_, res| {
                    *target.lock().unwrap() = res.allocations.texture_handle(motion_id);
                });
            });
        });
    }
}

fn read_motion_u16_pairs(app: &App, gpu: &acacia_gpu::GpuDevice, texture_id: GpuTextureId) -> Vec<[u16; 2]> {
    let textures = app.world.resource::<acacia_gpu::TextureStore>();
    let texture = textures.texture(texture_id).unwrap();
    let row_bytes = (SIZE * 4).div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "motion_probe_readback",
            u64::from(row_bytes * SIZE),
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("read_motion_texture"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(SIZE),
            },
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut values = Vec::with_capacity((SIZE * SIZE) as usize);
    pollster::block_on(
        gpu.map_buffer(&staging, 0..staging.size(), Some(submission), |bytes: &[u8]| {
            for row in bytes.chunks_exact(row_bytes as usize) {
                for px in row[..(SIZE * 4) as usize].as_chunks::<4>().0 {
                    values.push([u16::from_le_bytes([px[0], px[1]]), u16::from_le_bytes([px[2], px[3]])]);
                }
            }
        }),
    )
    .unwrap();
    values
}

fn is_nonzero_f16(bits: u16) -> bool {
    (bits & 0x7FFF) != 0
}

#[derive(Clone, Copy, Debug)]
enum CasterRendererKind {
    Rigid,
    Skinned,
    Instanced,
}

#[test]
fn shadows_only_casts_offscreen_and_onscreen_without_drawing_depth_or_motion() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for kind in [
        CasterRendererKind::Rigid,
        CasterRendererKind::Skinned,
        CasterRendererKind::Instanced,
    ] {
        // Part A: Off-screen caster behind the camera still casts a directional shadow.
        {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
            face_view(&mut app, camera, 4.0);
            app.world
                .resource_mut::<acacia_light3d::shadow::ShadowConfig>()
                .max_distance = 60.0;
            sun(&mut app);
            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= 128, "{kind:?} offscreen lit baseline: {lit:?}");

            let mat = MaterialId(AssetId::new());
            app.world.resource_mut::<MaterialStore>().insert(mat, white());
            let offscreen_pos = FACE + Vec3::new(-20.0, 0.0, 20.0);
            let caster = app.world.spawn();
            match kind {
                CasterRendererKind::Rigid | CasterRendererKind::Skinned => {
                    app.world.add_component(
                        caster,
                        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                    );
                    app.world.add_component(
                        caster,
                        MeshRenderer::default()
                            .with_material(mat.into())
                            .with_shadow_casting_mode(ShadowCastingMode::ShadowsOnly),
                    );
                    app.world.add_component(
                        caster,
                        acacia_ecs::Transform3D::identity()
                            .with_local_position(offscreen_pos.to_script())
                            .with_local_scale(Vector3::splat(8.0))
                            .to_world(),
                    );
                    if matches!(kind, CasterRendererKind::Skinned) {
                        attach_identity_skin(&mut app, caster);
                    }
                }
                CasterRendererKind::Instanced => {
                    let mut inst = acacia_render3d::engine::instanced_mesh_renderer_from_handle(loaded(cube_mesh()))
                        .with_material(mat.into())
                        .unwrap()
                        .with_space(InstanceSpace::World)
                        .with_shadow_casting_mode(ShadowCastingMode::ShadowsOnly);
                    inst.set_transforms(&[Mat4::from_scale_rotation_translation(
                        Vec3::splat(8.0),
                        Quat::IDENTITY,
                        offscreen_pos,
                    )
                    .to_script()])
                        .unwrap();
                    app.world.add_component(caster, inst);
                    app.world.add_component(caster, WorldTransform3D::default());
                }
            }

            let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= shadowed[1].saturating_add(64),
                "{kind:?} offscreen ShadowsOnly must cast shadow: lit={lit:?}, shadowed={shadowed:?}"
            );
            assert!(
                !app.world.resource::<VisibilityBitset3D>().test(caster.index()),
                "{kind:?} offscreen ShadowsOnly must not be marked visible"
            );
            assert!(
                !draw_lists_contain(&app.world.resource::<DrawLists>(), caster),
                "{kind:?} offscreen ShadowsOnly must not enter DrawLists"
            );
        }

        // Part B: On-screen colored caster directly between camera and receiver.
        // Sun shines straight down -Z so the caster shadows the receiver right behind it.
        {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
            let motion_texture = Arc::new(Mutex::new(None));
            app.world
                .resource_mut::<AcaciaRenderer>()
                .add_feature(Box::new(MotionProbeFeature {
                    motion_texture: Arc::clone(&motion_texture),
                }));
            face_view(&mut app, camera, 12.0);
            app.world
                .resource_mut::<acacia_light3d::shadow::ShadowConfig>()
                .max_distance = 60.0;
            let direct_sun = app.world.spawn();
            app.world.add_component(
                direct_sun,
                DirectionalLight3D::default()
                    .with_intensity(2.0)
                    .unwrap()
                    .with_casts_shadows(true),
            );
            app.world.add_component(
                direct_sun,
                acacia_ecs::Transform3D::identity()
                    .with_local_rotation(Quat::from_rotation_y(PI).to_script())
                    .to_world(),
            );
            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= 128, "{kind:?} onscreen lit baseline: {lit:?}");

            let green_mat = MaterialId(AssetId::new());
            app.world
                .resource_mut::<MaterialStore>()
                .insert(green_mat, PbrMaterial::default().with_base_color(Color::GREEN));
            let pos_a = FACE + Vec3::new(0.0, 0.0, 4.0);
            let pos_b = FACE + Vec3::new(0.5, 0.0, 4.0);
            let pos_c = FACE + Vec3::new(-0.5, 0.0, 4.0);
            let caster = app.world.spawn();
            match kind {
                CasterRendererKind::Rigid | CasterRendererKind::Skinned => {
                    app.world.add_component(
                        caster,
                        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                    );
                    app.world.add_component(
                        caster,
                        MeshRenderer::default()
                            .with_material(green_mat.into())
                            .with_shadow_casting_mode(ShadowCastingMode::On),
                    );
                    app.world.add_component(
                        caster,
                        acacia_ecs::Transform3D::identity()
                            .with_local_position(pos_a.to_script())
                            .with_local_scale(Vector3::splat(4.0))
                            .to_world(),
                    );
                    if matches!(kind, CasterRendererKind::Skinned) {
                        attach_identity_skin(&mut app, caster);
                    }
                }
                CasterRendererKind::Instanced => {
                    let mut inst = acacia_render3d::engine::instanced_mesh_renderer_from_handle(loaded(cube_mesh()))
                        .with_material(green_mat.into())
                        .unwrap()
                        .with_space(InstanceSpace::World)
                        .with_shadow_casting_mode(ShadowCastingMode::On);
                    inst.set_transforms(&[Mat4::from_scale_rotation_translation(
                        Vec3::splat(4.0),
                        Quat::IDENTITY,
                        pos_a,
                    )
                    .to_script()])
                        .unwrap();
                    app.world.add_component(caster, inst);
                    app.world.add_component(caster, WorldTransform3D::default());
                }
            }

            let move_caster = |app: &mut App, pos: Vec3| match kind {
                CasterRendererKind::Rigid | CasterRendererKind::Skinned => {
                    *app.world.get_component_mut::<WorldTransform3D>(caster).unwrap() =
                        acacia_ecs::Transform3D::identity()
                            .with_local_position(pos.to_script())
                            .with_local_scale(Vector3::splat(4.0))
                            .to_world();
                }
                CasterRendererKind::Instanced => {
                    app.world
                        .get_component_mut::<InstancedMeshRenderer>(caster)
                        .unwrap()
                        .set_transforms(&[
                            Mat4::from_scale_rotation_translation(Vec3::splat(4.0), Quat::IDENTITY, pos).to_script(),
                        ])
                        .unwrap();
                }
            };
            let set_mode = |app: &mut App, mode: ShadowCastingMode| match kind {
                CasterRendererKind::Rigid | CasterRendererKind::Skinned => {
                    app.world
                        .get_component_mut::<MeshRenderer>(caster)
                        .unwrap()
                        .set_shadow_casting_mode(mode);
                }
                CasterRendererKind::Instanced => {
                    app.world
                        .get_component_mut::<InstancedMeshRenderer>(caster)
                        .unwrap()
                        .set_shadow_casting_mode(mode);
                }
            };

            // Frame 1 (On, stationary at pos_a): green caster covers center pixel.
            let on_center = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                on_center[1] >= on_center[0].saturating_add(64) && on_center[1] >= on_center[2].saturating_add(64),
                "{kind:?} under On must draw green caster: {on_center:?}"
            );
            assert!(
                draw_lists_contain(&app.world.resource::<DrawLists>(), caster),
                "{kind:?} under On must enter DrawLists"
            );

            // Frame 2 (On, moved to pos_b): moving caster writes non-zero GPU motion vectors.
            move_caster(&mut app, pos_b);
            let _ = render(&mut app, &target, &gpu);
            let tex_on = motion_texture.lock().unwrap().expect("motion texture captured");
            let motion_on = read_motion_u16_pairs(&app, &gpu, tex_on);
            assert!(
                motion_on.iter().any(|&[x, y]| is_nonzero_f16(x) || is_nonzero_f16(y)),
                "{kind:?} moving under On must write non-zero motion pixels"
            );

            // Frame 3 -> 4 (ShadowsOnly, moved from pos_b to pos_c):
            // invisible in color & depth, casts shadow onto white receiver behind it,
            // absent from VisibilityBitset3D and DrawLists, and writes ZERO motion vectors.
            set_mode(&mut app, ShadowCastingMode::ShadowsOnly);
            move_caster(&mut app, pos_c);
            let so_center = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                so_center[0].abs_diff(so_center[1]) <= 4 && so_center[1].abs_diff(so_center[2]) <= 4,
                "{kind:?} ShadowsOnly must be invisible (white receiver behind, not green caster): {so_center:?}"
            );
            assert!(
                lit[1] >= so_center[1].saturating_add(64),
                "{kind:?} ShadowsOnly must shadow the receiver behind it: lit={lit:?}, so={so_center:?}"
            );
            assert!(
                !app.world.resource::<VisibilityBitset3D>().test(caster.index()),
                "{kind:?} onscreen ShadowsOnly must not be in VisibilityBitset3D"
            );
            assert!(
                !draw_lists_contain(&app.world.resource::<DrawLists>(), caster),
                "{kind:?} onscreen ShadowsOnly must not enter DrawLists"
            );
            let tex_so = motion_texture.lock().unwrap().expect("motion texture captured");
            let motion_so = read_motion_u16_pairs(&app, &gpu, tex_so);
            assert!(
                motion_so.iter().all(|&[x, y]| !is_nonzero_f16(x) && !is_nonzero_f16(y)),
                "{kind:?} moving under ShadowsOnly must write zero motion pixels"
            );

            // Runtime transition back to On makes the green caster visible again.
            set_mode(&mut app, ShadowCastingMode::On);
            let back_on = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                back_on[1] >= back_on[0].saturating_add(64) && back_on[1] >= back_on[2].saturating_add(64),
                "{kind:?} runtime ShadowsOnly -> On must draw green caster again: {back_on:?}"
            );
        }
    }
}

#[test]
fn instanced_mesh_runtime_shadow_mode_transitions_update_shadows_in_both_directions() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 120.0);
    sun(&mut app);
    let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(lit[1] >= 128, "lit baseline: {lit:?}");

    let toward_light = Vec3::new(-1.0, 0.0, 1.0).normalize();
    let front_rot = Quat::from_rotation_arc(Vec3::Y, toward_light);
    let mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(mat, white());
    let mut inst = acacia_render3d::engine::instanced_mesh_renderer_from_handle(loaded(plane_mesh()))
        .with_material(mat.into())
        .unwrap()
        .with_space(InstanceSpace::World)
        .with_shadow_casting_mode(ShadowCastingMode::On);
    inst.set_transforms(&[Mat4::from_scale_rotation_translation(
        Vec3::splat(16.0),
        front_rot,
        FACE + Vec3::new(-20.0, 0.0, 20.0),
    )
    .to_script()])
        .unwrap();
    let caster = app.world.spawn();
    app.world.add_component(caster, inst);
    app.world.add_component(caster, WorldTransform3D::default());

    let front_on = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(
        near(front_on, lit, 4),
        "instanced front plane On: {front_on:?} vs {lit:?}"
    );

    app.world
        .get_component_mut::<InstancedMeshRenderer>(caster)
        .unwrap()
        .set_shadow_casting_mode(ShadowCastingMode::TwoSided);
    let front_two_sided = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(
        lit[1] >= front_two_sided[1].saturating_add(64),
        "instanced front plane TwoSided must shadow: {front_two_sided:?} vs {lit:?}"
    );

    app.world
        .get_component_mut::<InstancedMeshRenderer>(caster)
        .unwrap()
        .set_shadow_casting_mode(ShadowCastingMode::Off);
    let off = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(near(off, lit, 4), "instanced Off must clear shadow: {off:?} vs {lit:?}");

    app.world
        .get_component_mut::<InstancedMeshRenderer>(caster)
        .unwrap()
        .set_shadow_casting_mode(ShadowCastingMode::TwoSided);
    let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(
        near(restored, front_two_sided, 4),
        "instanced Off -> TwoSided must restore shadow: {restored:?} vs {front_two_sided:?}"
    );
}

#[test]
fn double_sided_material_casts_from_both_sides_without_self_shadowing_closed_mesh() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let toward_light = Vec3::new(-1.0, 0.0, 1.0).normalize();
    let front_facing_light = Quat::from_rotation_arc(Vec3::Y, toward_light);

    for extra in [NO_EXTRA, FORWARD] {
        // 1. A front-facing single-sided plane under ShadowCastingMode::On casts
        // nothing with a single-sided material, and casts a shadow with a
        // double-sided material.
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
        face_view(&mut app, camera, 120.0);
        sun(&mut app);
        let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(lit[1] >= 128, "unoccluded receiver must be lit: {lit:?}");

        let single_mat = MaterialId(AssetId::new());
        let double_mat = MaterialId(AssetId::new());
        {
            let mut store = app.world.resource_mut::<MaterialStore>();
            store.insert(single_mat, white());
            store.insert(double_mat, white().with_double_sided(true));
        }
        let caster = app.world.spawn();
        app.world.add_component(
            caster,
            acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
        );
        app.world.add_component(
            caster,
            MeshRenderer::default()
                .with_material(single_mat.into())
                .with_shadow_casting_mode(ShadowCastingMode::On),
        );
        app.world.add_component(
            caster,
            acacia_ecs::Transform3D::identity()
                .with_local_position((FACE + Vec3::new(-20.0, 0.0, 20.0)).to_script())
                .with_local_rotation(front_facing_light.to_script())
                .with_local_scale(Vector3::splat(16.0))
                .to_world(),
        );
        let single_sided = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(single_sided, lit, 4),
            "front-facing plane with single-sided material under On must not shadow: {single_sided:?} vs {lit:?}"
        );

        app.world
            .get_component_mut::<MeshRenderer>(caster)
            .unwrap()
            .set_material(double_mat.into());
        let double_sided = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            lit[1] >= double_sided[1].saturating_add(64),
            "front-facing plane with double-sided material under On must shadow: {double_sided:?} vs {lit:?}"
        );

        // 2. A lit closed mesh with a double-sided material under On does not
        // shadow itself at ShadowConfig::default().
        for light_kind in [LightKind::Sun, LightKind::Spot, LightKind::Point] {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white().with_double_sided(true), extra);
            face_view(&mut app, camera, 12.0);
            let receiver = receiver_entity(&app);
            let light = app.world.spawn();
            match light_kind {
                LightKind::Sun => {
                    app.world.add_component(
                        light,
                        DirectionalLight3D::default()
                            .with_intensity(2.0)
                            .unwrap()
                            .with_casts_shadows(true),
                    );
                    app.world.add_component(
                        light,
                        acacia_ecs::Transform3D::identity()
                            .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4).to_script())
                            .to_world(),
                    );
                }
                LightKind::Spot => {
                    app.world.add_component(
                        light,
                        SpotLight3D::default()
                            .with_intensity(4000.0)
                            .unwrap()
                            .with_range(40.0)
                            .unwrap()
                            .with_casts_shadows(true),
                    );
                    app.world.add_component(
                        light,
                        acacia_ecs::Transform3D::identity()
                            .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
                            .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4).to_script())
                            .to_world(),
                    );
                }
                LightKind::Point => {
                    app.world.add_component(
                        light,
                        PointLight3D::default()
                            .with_intensity(4000.0)
                            .unwrap()
                            .with_range(40.0)
                            .unwrap()
                            .with_casts_shadows(true),
                    );
                    app.world.add_component(
                        light,
                        acacia_ecs::Transform3D::identity()
                            .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
                            .to_world(),
                    );
                }
            }

            app.world
                .get_component_mut::<MeshRenderer>(receiver)
                .unwrap()
                .set_shadow_casting_mode(ShadowCastingMode::Off);
            let ref_frame = render(&mut app, &target, &gpu);
            let ref_center = pixel(&ref_frame, SIZE / 2);
            assert!(
                ref_center[1] >= 128,
                "double-sided closed mesh under {light_kind:?}: reference Off must be lit, got {ref_center:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(receiver)
                .unwrap()
                .set_shadow_casting_mode(ShadowCastingMode::On);
            let on_frame = render(&mut app, &target, &gpu);
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let x = (SIZE as i32 / 2 + dx * 4) as u32;
                    let y = (SIZE as i32 / 2 + dy * 4) as u32;
                    let expected = rgba_at(&ref_frame, x, y);
                    let actual = rgba_at(&on_frame, x, y);
                    assert!(
                        near(actual, expected, 4),
                        "double-sided closed mesh under {light_kind:?} self-shadowed at ({x},{y}): \
                         On={actual:?}, Off={expected:?}"
                    );
                }
            }
        }
    }
}
