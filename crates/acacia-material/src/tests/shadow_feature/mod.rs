use super::settings::{LoggedShadowOverrides, fit_atlas_size};
use super::*;
use acacia_binary::{Table, Value};
use acacia_core::SettingValue;
use acacia_core::engine::ToScript;
use acacia_light3d::Shadows;
use acacia_light3d::shadow::{ShadowFilter, ShadowQuality};
use acacia_render::engine::{CurrentCameraRenderOverrides, NativeRenderFeature};
use acacia_render::{AcaciaRenderFeatureConfig, AcaciaRendererConfig, CameraRenderOverrides};

#[test]
fn shadow_feature_id() {
    let feature = AcaciaShadowFeature;
    assert_eq!(feature.id(), "acacia::shadow");
}

#[test]
fn shadow_feature_produces_depth() {
    let feature = AcaciaShadowFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert_eq!(produces[0], PipelineSlot::Depth("shadow_atlas".into()));
}

#[test]
fn shadow_feature_requires_nothing() {
    let feature = AcaciaShadowFeature;
    assert!(feature.requires().is_empty());
}

#[test]
fn shadow_feature_builds_pass() {
    let feature = AcaciaShadowFeature;
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);
    assert_eq!(graph.pass_count(), 1);
    assert_eq!(graph.resource_count(), 1);
}

#[test]
fn shadow_feature_is_active_by_default() {
    let feature = AcaciaShadowFeature;
    assert!(feature.is_active());
}

/// A 3D renderer whose enabled shadow feature saves `settings`.
fn shadow_renderer(settings: &[(&str, Value)]) -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".to_owned()),
        rendering_path: None,
        settings: Table::new(),
        features: vec![AcaciaRenderFeatureConfig {
            id: "acacia::shadow".to_owned(),
            enabled: true,
            settings: settings
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone()))
                .collect(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    }
}

/// Make the output under way one whose camera overrides the shadow
/// feature's `settings`.
fn draw_with_camera_shadow_overrides(world: &mut World, settings: &[(&str, SettingValue)]) {
    let mut overrides = CameraRenderOverrides::default();
    for (key, value) in settings {
        overrides.set_feature_setting("acacia::shadow", *key, value.clone());
    }
    world.insert_resource(CurrentCameraRenderOverrides(overrides));
}

#[test]
fn an_output_draws_with_its_cameras_shadow_overrides() {
    let mut world = World::new();
    apply_shadow_settings(
        &mut world,
        &shadow_renderer(&[
            ("max_distance", Value::Float(80.0)),
            ("atlas_size", Value::Integer(1024)),
        ]),
    );
    draw_with_camera_shadow_overrides(
        &mut world,
        &[
            ("max_distance", SettingValue::Float(25.0)),
            ("depth_bias", SettingValue::Float(0.25)),
            ("normal_bias", SettingValue::Float(0.5)),
            ("filter", SettingValue::Enum(1)),
            ("cascade_split_lambda", SettingValue::Float(0.75)),
            ("atlas_size", SettingValue::UInt(4096)),
            ("cascade_count", SettingValue::UInt(2)),
            ("slope_bias", SettingValue::Float(3.0)),
        ],
    );

    let output = output_shadow_config(&mut world).expect("the world draws shadows");
    assert_eq!(output.max_distance, 25.0);
    assert_eq!(output.depth_bias, 0.25);
    assert_eq!(output.normal_bias, 0.5);
    assert_eq!(output.filter, ShadowFilter::Hard);
    assert_eq!(output.cascade_split_lambda, 0.75);
    let frame = ShadowConfig::clone(&world.resource::<ShadowConfig>());
    assert_eq!(frame.atlas_size, 1024);
    assert_eq!(frame.max_distance, 80.0);
    assert_eq!(
        (output.atlas_size, output.cascade_count, output.slope_bias),
        (frame.atlas_size, frame.cascade_count, frame.slope_bias),
        "the frame's shadow maps and depth pipelines keep the renderer's sizes"
    );
}

#[test]
fn a_cameras_shadow_quality_sets_the_distance_its_renderer_leaves_unset() {
    let mut world = World::new();
    apply_shadow_settings(&mut world, &shadow_renderer(&[]));
    draw_with_camera_shadow_overrides(&mut world, &[("quality", SettingValue::Enum(2))]);
    let output = output_shadow_config(&mut world).expect("the world draws shadows");
    assert_eq!(output.max_distance, 1500.0);
    assert_eq!(output.cascade_count, world.resource::<ShadowConfig>().cascade_count);

    apply_shadow_settings(&mut world, &shadow_renderer(&[("max_distance", Value::Float(80.0))]));
    let output = output_shadow_config(&mut world).expect("the world draws shadows");
    assert_eq!(output.max_distance, 80.0, "a distance the renderer sets stays");
}

#[test]
fn an_output_without_valid_camera_shadow_overrides_draws_the_worlds_shadows() {
    let mut world = World::new();
    assert_eq!(output_shadow_config(&mut world), None);
    apply_shadow_settings(&mut world, &shadow_renderer(&[("max_distance", Value::Float(80.0))]));
    let frame = ShadowConfig::clone(&world.resource::<ShadowConfig>());
    assert_eq!(output_shadow_config(&mut world), Some(frame.clone()));

    draw_with_camera_shadow_overrides(
        &mut world,
        &[
            ("max_distance", SettingValue::Float(25.0)),
            ("cascade_split_lambda", SettingValue::Float(2.0)),
        ],
    );
    assert_eq!(
        output_shadow_config(&mut world),
        Some(frame),
        "overrides the schema refuses are skipped together"
    );
}

#[test]
fn a_refused_camera_override_is_logged_once_for_each_camera() {
    let mut world = World::new();
    apply_shadow_settings(&mut world, &shadow_renderer(&[]));
    let logged = |world: &World| {
        world
            .get_resource::<LoggedShadowOverrides>()
            .map_or(0, |logged| logged.0.len())
    };
    draw_with_camera_shadow_overrides(&mut world, &[("cascade_split_lambda", SettingValue::Float(2.0))]);
    for _ in 0..3 {
        output_shadow_config(&mut world);
    }
    assert_eq!(logged(&world), 1, "one refusal of one camera, drawn three times");

    let camera = world.spawn();
    world.insert_resource(acacia_render::CurrentRenderView {
        entity: Some(camera),
        space: acacia_render::RenderViewSpace::World3D,
        target_texture: None,
        view_projection: Mat4::IDENTITY,
        unjittered_view_projection: Mat4::IDENTITY,
        previous_view_projection: Mat4::IDENTITY,
        jitter: glam::Vec2::ZERO,
        previous_jitter: glam::Vec2::ZERO,
        camera_rotation: glam::Quat::IDENTITY,
    });
    for _ in 0..3 {
        output_shadow_config(&mut world);
    }
    assert_eq!(logged(&world), 2, "another camera's refusal is logged once more");

    draw_with_camera_shadow_overrides(&mut world, &[("max_distance", SettingValue::Float(0.0))]);
    output_shadow_config(&mut world);
    output_shadow_config(&mut world);
    assert_eq!(logged(&world), 3, "another refusal of the camera is logged once");
}

fn shadow_options(set: impl FnOnce(&mut Shadows)) -> Shadows {
    let mut shadows = Shadows::default();
    set(&mut shadows);
    shadows
}

#[test]
fn changed_shadow_options_replace_the_renderers_settings() {
    let mut world = World::new();
    world.insert_resource(Shadows::default());
    apply_shadow_settings(
        &mut world,
        &shadow_renderer(&[
            ("atlas_size", Value::Integer(1024)),
            ("cascade_count", Value::Integer(2)),
            ("filter", Value::Integer(0)),
        ]),
    );
    let renderer = ShadowConfig::clone(&world.resource::<ShadowConfig>());

    world.insert_resource(shadow_options(|shadows| {
        shadows.set_quality(Some(ShadowQuality::High));
        shadows.set_atlas_size(Some(4096)).unwrap();
        shadows.set_cascade_count(Some(3)).unwrap();
        shadows.set_filter(Some(ShadowFilter::Pcss));
    }));
    apply_shadow_options(&mut world);

    let frame = ShadowConfig::clone(&world.resource::<ShadowConfig>());
    assert_eq!(frame.quality, ShadowQuality::High);
    assert_eq!((frame.atlas_size, frame.cascade_count), (4096, 3));
    assert_eq!(frame.filter, ShadowFilter::Pcss);
    assert_eq!(
        frame.max_distance, 1500.0,
        "the quality fills what the renderer leaves unset"
    );

    world.insert_resource(shadow_options(|shadows| {
        shadows.set_filter(Some(ShadowFilter::Hard));
    }));
    apply_shadow_options(&mut world);
    assert_eq!(world.resource::<ShadowConfig>().filter, ShadowFilter::Hard);

    world.insert_resource(shadow_options(|shadows| {
        shadows.set_filter(Some(ShadowFilter::Pcf));
    }));
    apply_shadow_options(&mut world);
    assert_eq!(world.resource::<ShadowConfig>().filter, ShadowFilter::Pcf);

    world.insert_resource(Shadows::default());
    apply_shadow_options(&mut world);
    assert_eq!(*world.resource::<ShadowConfig>(), renderer);
}

#[test]
fn an_atlas_at_or_under_the_device_limit_is_drawn_as_set() {
    let config = |atlas_size| ShadowConfig {
        atlas_size,
        ..ShadowConfig::default()
    };
    assert_eq!(fit_atlas_size(config(8192), 8192), config(8192), "at the limit");
    assert_eq!(fit_atlas_size(config(2048), 8192), config(2048), "under the limit");
}

#[test]
fn an_atlas_over_the_device_limit_and_its_tiles_fit_the_device() {
    let asked = ShadowConfig {
        atlas_size: 65_536,
        ..ShadowConfig::default()
    };
    let fitted = fit_atlas_size(asked.clone(), 8192);
    assert_eq!(
        fitted,
        ShadowConfig {
            atlas_size: 8192,
            ..asked
        }
    );
    assert!(cascade_array_resolution(&fitted, 1) <= 8192);
    assert!(point_cube_resolution(&fitted) <= 8192);
    assert!(spot_array_resolution(&fitted) <= 8192);
    assert_eq!(fit_atlas_size(fitted, 0).atlas_size, 1, "an atlas keeps a texel");
}

#[test]
fn a_world_without_a_device_draws_the_atlas_as_set() {
    let mut world = World::new();
    world.insert_resource(shadow_options(|shadows| shadows.set_atlas_size(Some(65_536)).unwrap()));
    apply_shadow_settings(&mut world, &shadow_renderer(&[]));
    assert_eq!(world.resource::<ShadowConfig>().atlas_size, 65_536);
    assert_eq!(world.resource::<Shadows>().atlas_size(), Some(65_536));
}

#[test]
fn a_renderer_applied_after_the_options_keeps_them() {
    let mut world = World::new();
    world.insert_resource(shadow_options(|shadows| shadows.set_atlas_size(Some(512)).unwrap()));

    apply_shadow_settings(&mut world, &shadow_renderer(&[("atlas_size", Value::Integer(1024))]));

    assert_eq!(world.resource::<ShadowConfig>().atlas_size, 512);
}

#[test]
fn a_cameras_shadow_overrides_lie_over_the_options() {
    let mut world = World::new();
    world.insert_resource(shadow_options(|shadows| shadows.set_filter(Some(ShadowFilter::Pcss))));
    apply_shadow_settings(&mut world, &shadow_renderer(&[("filter", Value::Integer(0))]));
    draw_with_camera_shadow_overrides(&mut world, &[("max_distance", SettingValue::Float(25.0))]);
    let output = output_shadow_config(&mut world).expect("the world draws shadows");
    assert_eq!(output.filter, ShadowFilter::Pcss);
    assert_eq!(output.max_distance, 25.0);

    draw_with_camera_shadow_overrides(&mut world, &[("filter", SettingValue::Enum(1))]);
    let output = output_shadow_config(&mut world).expect("the world draws shadows");
    assert_eq!(output.filter, ShadowFilter::Hard);
}

#[test]
fn unchanged_options_leave_the_shadows_and_a_world_without_shadows_gets_none() {
    let mut world = World::new();
    world.insert_resource(Shadows::default());
    let installed = ShadowConfig {
        atlas_size: 777,
        ..ShadowConfig::default()
    };
    world.insert_resource(installed.clone());
    apply_shadow_options(&mut world);
    assert_eq!(*world.resource::<ShadowConfig>(), installed);

    let mut world = World::new();
    world.insert_resource(shadow_options(|shadows| shadows.set_cascade_count(Some(1)).unwrap()));
    apply_shadow_options(&mut world);
    assert!(world.get_resource::<ShadowConfig>().is_none());
}

#[test]
fn the_shadow_feature_reads_camera_overrides_itself() {
    assert!(AcaciaShadowFeature.handles_camera_override_settings());
}

#[test]
fn frustum_corners_at_identity_are_finite() {
    let inv_vp = Mat4::IDENTITY;
    let corners = frustum_corners_world(inv_vp, 0.0, 1.0, glam::Vec2::ZERO);
    for corner in &corners {
        assert!(corner.x.is_finite());
        assert!(corner.y.is_finite());
        assert!(corner.z.is_finite());
    }
}

#[test]
fn view_depth_to_ndc_supports_each_camera_projection() {
    let near = 0.1;
    let far = 100.0;
    for projection in [
        glam::camera::rh::proj::directx::perspective(1.0, 1.0, near, far),
        glam::camera::rh::proj::directx::orthographic(-8.0, 8.0, -5.0, 5.0, near, far),
    ] {
        let ndc_near = view_depth_to_ndc(near, projection);
        let ndc_far = view_depth_to_ndc(far, projection);
        assert!((ndc_near - 0.0).abs() < 1e-5, "near NDC should be ~0: {ndc_near}");
        assert!((ndc_far - 1.0).abs() < 1e-5, "far NDC should be ~1: {ndc_far}");
    }
}

fn local_shadow_state() -> ShadowState {
    let mut state = ShadowState::default();
    for face_index in 0..POINT_SHADOW_FACE_COUNT {
        state.local_shadows.push(LocalShadowData {
            view_proj: Mat4::IDENTITY,
            world_position: Vec3::ZERO,
            viewport: [0, 0, 64, 64],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            light_index: 0,
            face_index,
            kind: LocalShadowKind::PointFace,
            point_cube_index: 0,
            spot_array_index: 0,
            bias: None,
        });
    }
    state.local_shadows.push(LocalShadowData {
        view_proj: Mat4::IDENTITY,
        world_position: Vec3::ZERO,
        viewport: [0, 0, 64, 64],
        uv_rect: [0.0; 4],
        light_index: 1,
        face_index: 0,
        kind: LocalShadowKind::Spot,
        point_cube_index: 0,
        spot_array_index: 0,
        bias: None,
    });
    state
}

#[test]
fn outputs_draw_no_local_shadow_maps() {
    let mut world = World::new();
    world.insert_resource(local_shadow_state());
    world.insert_resource(MultiviewSupport(SPOT_MULTIVIEW_VIEWS));
    for _ in 0..2 {
        let mut graph = RhiRenderGraph::new(64, 64);
        acacia_render::engine::run_feature_passes(&AcaciaShadowFeature, &mut graph, &world);
        let names: Vec<_> = (0..graph.pass_count())
            .map(|index| graph.pass(index).unwrap().name())
            .collect();
        assert!(
            names
                .iter()
                .all(|name| !name.starts_with("shadow_point") && !name.starts_with("shadow_spot")),
            "{names:?}"
        );
    }
}

#[test]
fn the_frame_draws_local_shadow_layers_and_outputs_only_import_them() {
    let mut world = World::new();
    world.insert_resource(local_shadow_state());
    world.insert_resource(LocalShadowMaps {
        points: Some(acacia_gpu::GpuTextureId::PLACEHOLDER),
        spots: Some(acacia_gpu::GpuTextureId::PLACEHOLDER),
        ..Default::default()
    });
    let mut frame = RhiRenderGraph::frame_scoped(64, 64);
    acacia_render::engine::run_feature_frame_passes(&AcaciaShadowFeature, &mut frame, &world);
    assert_eq!(frame.pass_count(), 7);
    assert!(frame.has_resource("shadow_point_cubes"));
    assert!(frame.has_resource("shadow_spot_array"));
    frame.compile().expect("imported local maps form a valid frame graph");
    for _ in 0..2 {
        let mut output = RhiRenderGraph::new(64, 64);
        acacia_render::engine::run_feature_passes(&AcaciaShadowFeature, &mut output, &world);
        assert_eq!(output.pass_count(), 1);
        assert!(output.has_resource("shadow_point_cubes"));
        assert!(output.has_resource("shadow_spot_array"));
    }
}

#[test]
fn shadow_casters_capture_and_pipeline_selection_policies() {
    use crate::draw::{DrawCommand, MaterialPassBindGroups};
    use crate::sort_key::SortKey;
    use acacia_core::{AlphaMode, AssetId, MaterialPipelineKind, ShadowCastingMode};
    use acacia_gpu::{GpuBindGroupId, GpuBufferId};
    use acacia_mesh::MeshVertexAttributes;
    use acacia_render3d::{GpuMesh, MaterialId};

    let make_cmd = |shadow_casting_mode, material_passes, alpha_mode, double_sided| DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(MaterialPassMask::SHADOW, GpuBindGroupId::PLACEHOLDER),
        slot: 0,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode,
        pipeline_kind: MaterialPipelineKind::Lit,
        shader: crate::draw::DrawShader::Builtin,
        material_passes,
        shadow_casting_mode,
        sort_key: SortKey::encode(0, 0, 0, 1),
        crossfade: false,
        double_sided,
        instances: None,
        lod_fade: 0.0,
    };

    let mut casters = ShadowCasters::default();
    casters.capture(&make_cmd(
        ShadowCastingMode::Off,
        MaterialPassMask::SHADOW,
        AlphaMode::Opaque,
        false,
    ));
    casters.capture(&make_cmd(
        ShadowCastingMode::On,
        MaterialPassMask::FORWARD,
        AlphaMode::Opaque,
        false,
    ));
    casters.capture(&make_cmd(
        ShadowCastingMode::On,
        MaterialPassMask::SHADOW,
        AlphaMode::Blend,
        false,
    ));
    assert!(casters.is_empty());

    casters.capture(&make_cmd(
        ShadowCastingMode::On,
        MaterialPassMask::SHADOW,
        AlphaMode::Opaque,
        false,
    ));
    casters.capture(&make_cmd(
        ShadowCastingMode::ShadowsOnly,
        MaterialPassMask::SHADOW,
        AlphaMode::Opaque,
        false,
    ));
    casters.capture(&make_cmd(
        ShadowCastingMode::TwoSided,
        MaterialPassMask::SHADOW,
        AlphaMode::Opaque,
        false,
    ));
    casters.capture(&make_cmd(
        ShadowCastingMode::On,
        MaterialPassMask::SHADOW,
        AlphaMode::Opaque,
        true,
    ));
    assert!(!casters.is_empty());
    let plan = casters.plan_for(None).expect("shadow plan built");
    let runs = plan.runs_for(crate::opaque_batches::builder::SHADOW_BATCH_BUCKET);
    assert_eq!(runs.len(), 2, "culled and two-sided casters form distinct runs");
    assert!(!runs[0].pipeline.double_sided());
    assert!(runs[1].pipeline.double_sided());
    assert_eq!(plan.item_count(), 4);
    casters.clear();
    assert!(casters.is_empty());

    let prim = pipeline::depth_primitive_state();
    assert_eq!(prim.topology, acacia_rhi::PrimitiveTopology::TriangleList);
    assert_eq!(prim.front_face, acacia_core::FrontFace::Ccw);
    assert_eq!(prim.cull_mode, Some(acacia_rhi::Face::Front));

    for mirrored in [false, true] {
        let expected_front = if mirrored {
            acacia_core::FrontFace::Cw
        } else {
            acacia_core::FrontFace::Ccw
        };
        for mode in [
            acacia_core::ShadowCastingMode::On,
            acacia_core::ShadowCastingMode::ShadowsOnly,
        ] {
            let state = pipeline::depth_primitive_state_for(mode, mirrored);
            assert_eq!(state.front_face, expected_front);
            assert_eq!(state.cull_mode, Some(acacia_rhi::Face::Front));
        }
        let two_sided_prim = pipeline::depth_primitive_state_for(acacia_core::ShadowCastingMode::TwoSided, mirrored);
        assert_eq!(two_sided_prim.front_face, expected_front);
        assert_eq!(two_sided_prim.cull_mode, None);
    }

    let bias = pipeline::depth_bias_state(&ShadowConfig {
        depth_bias: 0.005,
        slope_bias: 1.5,
        ..Default::default()
    });
    assert_eq!(bias.constant, 5);
    assert_eq!(bias.slope_scale, 1.5);
}

#[test]
fn shadow_batch_plan_and_view_cull_params_follow_opaque_batches() {
    use crate::opaque_batches::builder::{
        OpaqueSourceEntry, SHADOW_BATCH_BUCKET, SHADOW_BATCH_PIPELINE, build_shadow_batch_plan,
        frustum_planes_from_frustum,
    };
    use crate::opaque_batches::compact::{
        MAX_COMPACT_CULL_VIEWS, compact_buffer_sizes, compact_params_for_views, shadow_cull_buffer_names,
    };
    use crate::opaque_batches::{ALWAYS_VISIBLE_SENTINEL, KEEP_GI_SENTINEL};
    use acacia_core::Frustum;
    use acacia_gpu::{GpuBindGroupId, GpuBufferId};

    let buf_id = |n| GpuBufferId::from_parts(n, 1).unwrap();
    let entry = |vb, ib, first_index, base_vertex, index_count, slot, count| OpaqueSourceEntry {
        bucket: SHADOW_BATCH_BUCKET,
        pipeline: SHADOW_BATCH_PIPELINE,
        deformed: false,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        mesh_kind: 0,
        vertex_buffer: vb,
        index_buffer: ib,
        first_index,
        base_vertex,
        index_count,
        table_slot: slot,
        instance_count: count,
        visibility_index: ALWAYS_VISIBLE_SENTINEL,
        gi_override: KEEP_GI_SENTINEL,
    };

    assert!(build_shadow_batch_plan(Vec::new(), true, 256).is_empty());

    let vb1 = buf_id(10);
    let ib1 = buf_id(11);
    let vb2 = buf_id(20);
    let ib2 = buf_id(21);
    let sources = vec![
        entry(vb2, ib2, 0, 0, 3, 30, 1),
        entry(vb1, ib1, 12, 4, 6, 10, 2),
        entry(vb1, ib1, 0, 0, 6, 5, 1),
        entry(vb1, ib1, 0, 0, 6, 8, 1),
    ];

    let direct = build_shadow_batch_plan(sources.clone(), true, 256);
    assert!(!direct.is_empty());
    assert_eq!(direct.item_count(), 5);
    assert_eq!(direct.batches().len(), 3);
    let runs = direct.runs_for(SHADOW_BATCH_BUCKET);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].first_batch, 0);
    assert_eq!(runs[0].batch_count, 2);
    assert_eq!(runs[1].first_batch, 2);
    assert_eq!(runs[1].batch_count, 1);
    assert_eq!(direct.batches()[0].compact_offset, 0);
    assert_eq!(direct.batches()[1].compact_offset, 2);
    assert_eq!(direct.batches()[2].compact_offset, 4);

    let sliced = build_shadow_batch_plan(sources, false, 256);
    assert_eq!(sliced.batches()[0].compact_offset, 0);
    assert_eq!(sliced.batches()[1].compact_offset, 16);
    assert_eq!(sliced.batches()[2].compact_offset, 32);
    assert_eq!(sliced.indirect_templates()[1].first_instance, 0);
    assert_eq!(
        compact_buffer_sizes(&sliced),
        (
            3 * std::mem::size_of::<acacia_render3d::DrawIndexedIndirectArgs>() as u64,
            48 * std::mem::size_of::<acacia_render3d::InstanceData>() as u64,
        )
    );

    let view0 = compute_spot_light_view_proj(Vec3::new(0.0, 5.0, 0.0), Vec3::NEG_Y, 1.0, 25.0);
    let view1 = compute_point_cube_face_view_proj(Vec3::new(1.0, 2.0, 3.0), 0, 20.0);
    let params = compact_params_for_views(&direct, &[view0, view1]);
    assert_eq!(params.cull_mode, 2);
    assert_eq!(params.view_count, 2);
    assert_eq!(params.item_count, 5);
    assert_eq!(params.visibility_word_count, 0);
    assert_eq!(params.items_word_offset, 3);
    assert_eq!(
        &params.frustum_planes[0..6],
        &frustum_planes_from_frustum(&Frustum::from_view_proj(view0.to_script()))
    );
    assert_eq!(
        &params.frustum_planes[6..12],
        &frustum_planes_from_frustum(&Frustum::from_view_proj(view1.to_script()))
    );
    assert_eq!(params.frustum_planes[12], [0.0; 4]);
    assert_eq!(MAX_COMPACT_CULL_VIEWS, 8);
    assert_eq!(
        shadow_cull_buffer_names("cascades"),
        (
            "shadow_cull_indirect_cascades".to_string(),
            "shadow_cull_instances_cascades".to_string(),
        )
    );
}

#[test]
fn shadow_view_classification_and_cascade_helpers_match_layout() {
    let base = LocalShadowData {
        light_index: 0,
        kind: LocalShadowKind::PointFace,
        point_cube_index: 0,
        face_index: 0,
        spot_array_index: 0,
        view_proj: Mat4::IDENTITY,
        viewport: [0, 0, 128, 128],
        uv_rect: [0.0; 4],
        world_position: Vec3::ZERO,
        bias: None,
    };
    let mut shadows: Vec<LocalShadowData> = (0..6)
        .map(|face| LocalShadowData {
            face_index: face,
            view_proj: Mat4::from_translation(Vec3::new(face as f32, 0.0, 0.0)),
            ..base
        })
        .collect();
    shadows.push(LocalShadowData {
        kind: LocalShadowKind::Spot,
        spot_array_index: 0,
        ..base
    });
    shadows.push(LocalShadowData {
        kind: LocalShadowKind::Spot,
        spot_array_index: 1,
        ..base
    });
    shadows.push(LocalShadowData {
        kind: LocalShadowKind::Spot,
        spot_array_index: SPOT_MULTIVIEW_VIEWS,
        ..base
    });

    let windows = local_passes::classify_spot_windows(&shadows);
    assert_eq!(windows[0], Some(None));
    assert_eq!(windows[1], Some(None));

    // Mixing per-light shadow bias within a spot multiview window disables multiview
    // batching for that window so each spot uses its own DepthBiasState pipeline.
    let mut mixed_bias = shadows.clone();
    mixed_bias[7].bias = Some(ShadowBias::default());
    let mixed_windows = local_passes::classify_spot_windows(&mixed_bias);
    assert_eq!(mixed_windows[0], None);
    assert_eq!(mixed_windows[1], Some(None));

    // Two spots in the same window sharing identical custom depth/slope bias still batch.
    let mut shared_bias = shadows.clone();
    let mut custom = ShadowBias::default();
    custom.depth = 0.02;
    custom.slope = 3.0;
    shared_bias[6].bias = Some(custom);
    shared_bias[7].bias = Some(custom);
    assert_eq!(local_passes::classify_spot_windows(&shared_bias)[0], Some(Some(custom)));
    assert!(local_passes::uses_multiview_spot_window(true, true));
    assert!(!local_passes::uses_multiview_spot_window(true, false));
    assert!(!local_passes::uses_multiview_spot_window(false, true));

    // Packed 4-face diagonal emitter (cube 0) followed by a 6-face point light (cube 1):
    // cube views and layer targets track point_cube_index * 6 + face_index, never slot / 6.
    let mut packed_state = ShadowState::default();
    for face_index in [0_u32, 2, 3, 4] {
        packed_state.local_shadows.push(LocalShadowData {
            light_index: 0,
            kind: LocalShadowKind::PointFace,
            point_cube_index: 0,
            face_index,
            uv_rect: [0.0, 0.0, 0.0, 0.0],
            ..base
        });
    }
    for face_index in 0..POINT_SHADOW_FACE_COUNT {
        packed_state.local_shadows.push(LocalShadowData {
            light_index: 1,
            kind: LocalShadowKind::PointFace,
            point_cube_index: 1,
            face_index,
            uv_rect: [1.0, 0.0, 0.0, 0.0],
            ..base
        });
    }
    assert_eq!(local_passes::point_cube_views(&packed_state.local_shadows, 0).len(), 4);
    assert_eq!(local_passes::point_cube_views(&packed_state.local_shadows, 1).len(), 6);
    assert_eq!(
        local_passes::local_layer_target(packed_state.local_shadows[4]),
        ("shadow_point_cubes", POINT_CUBE_ARRAY_LAYERS, 6)
    );
    let mut fallback_world = World::new();
    fallback_world.insert_resource(packed_state);
    fallback_world.insert_resource(LocalShadowMaps {
        points: Some(acacia_gpu::GpuTextureId::PLACEHOLDER),
        spots: Some(acacia_gpu::GpuTextureId::PLACEHOLDER),
        ..Default::default()
    });
    let mut frame = RhiRenderGraph::frame_scoped(64, 64);
    acacia_render::engine::run_feature_frame_passes(&AcaciaShadowFeature, &mut frame, &fallback_world);
    let pass_names: Vec<_> = (0..frame.pass_count())
        .map(|index| frame.pass(index).unwrap().name().to_string())
        .collect();
    // 4 drawn faces + 2 cleared inactive faces on cube 0, plus 6 drawn faces on cube 1.
    assert_eq!(pass_names.len(), 12, "{pass_names:?}");
    assert!(pass_names.iter().any(|n| n == "clear_shadow_point_cubes_layer_1"));
    assert!(pass_names.iter().any(|n| n == "clear_shadow_point_cubes_layer_5"));
    assert!(pass_names.iter().any(|n| n == "shadow_point_cubes_layer_6"));
    assert!(pass_names.iter().any(|n| n == "shadow_point_cubes_layer_11"));
    frame.compile().expect("packed single-layer fallback graph compiles");

    assert_eq!(local_passes::point_cube_views(&shadows, 0).len(), 6);
    assert_eq!(local_passes::point_cube_views(&shadows, 1).len(), 0);
    assert_eq!(local_passes::spot_window_views(&shadows, 0).len(), 2);
    assert_eq!(local_passes::spot_window_views(&shadows, 1).len(), 1);

    let point_layer = LocalShadowData {
        kind: LocalShadowKind::PointFace,
        point_cube_index: 1,
        face_index: 3,
        ..base
    };
    assert_eq!(
        local_passes::local_layer_target(point_layer),
        ("shadow_point_cubes", POINT_CUBE_ARRAY_LAYERS, 9)
    );
    assert_eq!(
        local_passes::local_layer_target(shadows[7]),
        ("shadow_spot_array", MAX_SPOT_SHADOWS, 1)
    );

    let mut cfg = ShadowConfig {
        cascade_count: 2,
        atlas_size: 512,
        ..Default::default()
    };
    assert_eq!(render::cascade_multiview_settings(&cfg, 2), (2, true, 256));
    assert_eq!(render::cascade_multiview_settings(&cfg, 1), (2, false, 256));
    cfg.cascade_count = 0;
    assert_eq!(render::cascade_multiview_settings(&cfg, 4), (1, false, 512));

    assert!(render::cascade_cull_views(None).is_empty());
    let mut state = ShadowState::default();
    state.cascades.push(CascadeData {
        view_proj: Mat4::from_translation(Vec3::Z),
        split_depth: 5.0,
        viewport: [0, 0, 64, 64],
        uv_rect: [0.0; 4],
    });
    assert_eq!(
        render::cascade_cull_views(Some(&state)),
        vec![Mat4::from_translation(Vec3::Z)]
    );
}

#[test]
fn caster_lod_resolves_from_instance_table() {
    use acacia_ecs::{RenderLayers, World, WorldTransform3D};
    use acacia_render3d::components::{BillboardRenderer, MeshRenderer};
    use acacia_render3d::{InstanceTable, LodCrossfade, LodIndex, install_instance_table, sync_instance_table};

    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    install_instance_table(&mut world);

    let synced = world.spawn();
    world.add_component(synced, WorldTransform3D::identity());
    world.add_component(synced, MeshRenderer::default());
    world.add_component(synced, LodIndex(2));
    sync_instance_table(&mut world);
    let unslotted = world.spawn();

    let mut table = world.remove_resource::<InstanceTable>().unwrap();
    let slot = table.slot_of(synced).expect("synced slot");
    assert_eq!(crate::systems::resolved_entity_lod(None, &table, synced), 2);
    assert_eq!(
        crate::systems::resolved_entity_lod(Some(&LodIndex(0)), &table, synced),
        2
    );
    assert_eq!(
        crate::systems::resolved_entity_lod(Some(&LodIndex(1)), &table, unslotted),
        1
    );
    assert_eq!(crate::systems::resolved_entity_lod(None, &table, unslotted), 0);

    let mut clamp_rec = *table.record(slot);
    clamp_rec.lod_level = 500;
    table.write_range(slot, &[clamp_rec]);
    assert_eq!(crate::systems::resolved_entity_lod(None, &table, synced), u8::MAX);
}
