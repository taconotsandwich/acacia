use acacia_core::Vector3;
use acacia_render::{CameraSourceKind, CurrentRenderCamera};
use glam::Vec3;

use super::*;

fn spawn_camera(world: &mut World, priority: i32, position: Vec3) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, Camera3D::default().with_priority(priority));
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(position, glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    entity
}

#[test]
fn view_uniform_uses_camera_view_projection_and_position() {
    let camera = Camera3D::default();
    let transform =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 5.0), glam::Quat::IDENTITY, glam::Vec3::ONE);

    let uniform = LineViewUniform::from_camera(&camera, &transform);
    let expected = (camera.view_matrix(&transform) * camera.projection_matrix())
        .to_glam()
        .to_cols_array_2d();

    assert_eq!(uniform.view_projection, expected);
    assert_eq!(uniform.camera_position, [0.0, 0.0, 5.0, 1.0]);
    // line.wgsl reads a mat4x4 and then a vec4.
    assert_eq!(size_of::<LineViewUniform>(), 80);
}

#[test]
fn each_output_views_lines_from_the_camera_drawing_it() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let main = spawn_camera(&mut world, 5, Vec3::new(0.0, 0.0, 10.0));
    let secondary = spawn_camera(&mut world, 0, Vec3::new(4.0, 2.0, -3.0));
    let view_of = |world: &World, entity| {
        let camera = Camera3D::clone(&world.get_component::<Camera3D>(entity).unwrap());
        let transform = *world.get_component::<WorldTransform3D>(entity).unwrap();
        LineViewUniform::from_camera(&camera, &transform)
    };

    // With no output named, the main camera draws.
    assert_eq!(output_view(&world), Some(view_of(&world, main)));

    world.insert_resource(CurrentRenderCamera {
        entity: Some(secondary),
        is_main: false,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    let view = output_view(&world).expect("the secondary camera draws its output");
    assert_eq!(view, view_of(&world, secondary));
    assert_eq!(view.camera_position, [4.0, 2.0, -3.0, 1.0]);
}

#[test]
fn an_output_without_a_camera_has_no_view() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    assert_eq!(output_view(&world), None);
}

#[test]
fn a_ribbon_buffer_grows_to_at_least_double_only_when_outgrown() {
    assert_eq!(grown_capacity(68, 0), Some(68));
    assert_eq!(grown_capacity(68, 68), None);
    assert_eq!(grown_capacity(40, 68), None);
    assert_eq!(grown_capacity(69, 68), Some(136));
    assert_eq!(grown_capacity(500, 68), Some(500));
}

#[test]
fn color_format_uses_hdr_format_without_a_frame_target() {
    use acacia_gpu::GpuTextureId;
    use acacia_render::FrameTargetKind;

    let mut world = World::new();
    world.insert_resource(RenderTargetSettings {
        hdr_format: acacia_rhi::TextureFormat::Rgba16Float,
        ..Default::default()
    });

    assert_eq!(
        line_color_format(&world, FRAME_TARGET_GRAPH_OUTPUT),
        acacia_rhi::TextureFormat::Rgba16Float
    );
    assert_eq!(line_color_format(&world, "hdr"), acacia_rhi::TextureFormat::Rgba16Float);

    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::GameView,
        GpuTextureId::PLACEHOLDER,
        1,
        1,
        TextureFormat::Bgra8UnormSrgb,
    ));
    assert_eq!(
        line_color_format(&world, FRAME_TARGET_GRAPH_OUTPUT),
        TextureFormat::Bgra8UnormSrgb
    );
    assert_eq!(line_color_format(&world, "hdr"), TextureFormat::Rgba16Float);
}

#[test]
fn render_target_and_pipeline_descriptors_match_line_pass() {
    assert_eq!(LineRenderTarget::default().target, "hdr");
    assert_eq!(LineRenderTarget::new("custom").target, "custom");

    let key = line_shader_key();
    assert_eq!(key.shader, "line");
    assert!(key.defines.is_empty());

    let view_layout = ribbon_bind_group_layout_descriptor("view", acacia_rhi::BufferBindingType::Uniform);
    assert_eq!(view_layout.label.as_deref(), Some("view"));
    assert_eq!(view_layout.entries.len(), 1);
    assert_eq!(view_layout.entries[0].binding, 0);
    assert_eq!(view_layout.entries[0].visibility, acacia_rhi::ShaderStages::VERTEX);
    assert_eq!(
        view_layout.entries[0].ty,
        acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        }
    );
    let storage_layout =
        ribbon_bind_group_layout_descriptor("ribbon", acacia_rhi::BufferBindingType::Storage { read_only: true });
    assert_eq!(
        storage_layout.entries[0].ty,
        acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        }
    );

    let depth = line_depth_stencil_state(TextureFormat::Depth24Plus);
    assert_eq!(depth.format, TextureFormat::Depth24Plus);
    assert_eq!(depth.depth_write_enabled, Some(false));
    assert_eq!(depth.depth_compare, Some(acacia_core::CompareFunction::LessEqual));

    let multisample = line_multisample_state(4);
    assert_eq!(multisample.count, 4);
    assert_eq!(multisample.mask, !0);
    assert!(!multisample.alpha_to_coverage_enabled);

    let blend = alpha_blend();
    assert_eq!(blend.color.src_factor, acacia_rhi::BlendFactor::SrcAlpha);
    assert_eq!(blend.color.dst_factor, acacia_rhi::BlendFactor::OneMinusSrcAlpha);
    assert_eq!(blend.color.operation, acacia_rhi::BlendOperation::Add);
    assert_eq!(blend.alpha.src_factor, acacia_rhi::BlendFactor::One);
    assert_eq!(blend.alpha.dst_factor, acacia_rhi::BlendFactor::OneMinusSrcAlpha);
    assert_eq!(blend.alpha.operation, acacia_rhi::BlendOperation::Add);
}

#[test]
fn render_and_view_upload_require_draws_and_a_camera_view() {
    assert_eq!(render_inputs::<u32, u32>(None, &[]), None);
    assert_eq!(render_inputs::<u32, u32>(None, &[1, 2]), None);
    assert_eq!(render_inputs(Some(7_u32), &[] as &[u32]), None);
    assert_eq!(render_inputs(Some(7_u32), &[1_u32]), Some((7_u32, &[1_u32][..])));

    let view = LineViewUniform::from_camera(&Camera3D::default(), &WorldTransform3D::default());
    assert_eq!(view_to_upload(0, Some(view)), None);
    assert_eq!(view_to_upload(1, None), None);
    assert_eq!(view_to_upload(1, Some(view)), Some(view));
}

#[test]
fn ribbon_upload_checks_revision_and_builds_storage_descriptor() {
    assert!(ribbon_needs_upload(None, 1));
    assert!(!ribbon_needs_upload(Some(1), 1));
    assert!(ribbon_needs_upload(Some(1), 2));

    let descriptor = ribbon_buffer_descriptor(256, MemoryIntent::CpuWriteOften);
    assert_eq!(descriptor.label.as_deref(), Some("acacia.line.ribbon_buffer"));
    assert_eq!(descriptor.size, 256);
    assert_eq!(descriptor.usage, BufferUsages::STORAGE | BufferUsages::COPY_DST);
    assert_eq!(descriptor.memory, MemoryIntent::CpuWriteOften);
}

#[test]
fn pipeline_target_reads_settings_and_detects_changes() {
    let mut world = World::new();
    let default_target = line_pipeline_target(&world);
    assert!(pipeline_needs_rebuild(None, default_target));
    assert!(!pipeline_needs_rebuild(Some(default_target), default_target));

    world.insert_resource(RenderTargetSettings {
        hdr_format: TextureFormat::Rgba8Unorm,
        depth_format: TextureFormat::Depth24Plus,
        sample_count: 4,
        ..Default::default()
    });
    let msaa_target = line_pipeline_target(&world);
    assert_eq!(msaa_target, (TextureFormat::Rgba8Unorm, TextureFormat::Depth24Plus, 4));
    assert!(pipeline_needs_rebuild(Some(default_target), msaa_target));
    assert!(pipeline_needs_rebuild(
        Some((TextureFormat::Rgba16Float, TextureFormat::Depth24Plus, 4)),
        msaa_target,
    ));
    assert!(pipeline_needs_rebuild(
        Some((TextureFormat::Rgba8Unorm, TextureFormat::Depth32Float, 4)),
        msaa_target,
    ));
    assert!(pipeline_needs_rebuild(
        Some((TextureFormat::Rgba8Unorm, TextureFormat::Depth24Plus, 1)),
        msaa_target,
    ));
}

#[test]
fn sync_world_selects_memory_intent_skips_missing_or_empty_and_tracks_eviction() {
    use crate::draw::{LineDrawCommand, LineMaterialBinding};
    use acacia_material::SortKey;

    let mut world = World::new();
    world.register_component::<LineRenderer>("LineRenderer");
    world.register_component::<TrailRenderer>("TrailRenderer");

    let mut cache: LineRibbonCache<u32> = LineRibbonCache::default();
    cache
        .sync_world::<()>(&world, None, |_, _, _, _, _| panic!("no lists means no writes"))
        .unwrap();
    assert_eq!(cache.draw_count(), 0);

    let line_entity = world.spawn();
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    line.rebuild_ribbon(None);
    world.add_component(line_entity, line);

    let trail_entity = world.spawn();
    let mut trail = TrailRenderer::default();
    trail.state.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
    trail.state.ring_buffer.record(Vec3::Y, 1.0, 0.0);
    trail.rebuild_ribbon(Vec3::Z);
    world.add_component(trail_entity, trail);

    let empty_line = world.spawn();
    world.add_component(empty_line, LineRenderer::default());

    let empty_trail = world.spawn();
    world.add_component(empty_trail, TrailRenderer::default());

    let missing = world.spawn();

    let cmd = |entity, source| LineDrawCommand {
        entity,
        source,
        material: LineMaterialBinding::DefaultUnlitTransparent,
        sort_key: SortKey::default(),
        sort_distance_sq: 0.0,
    };
    let both = LineDrawLists {
        transparent: vec![
            cmd(empty_line, LineSource::Line),
            cmd(empty_trail, LineSource::Trail),
            cmd(missing, LineSource::Line),
            cmd(missing, LineSource::Trail),
            cmd(line_entity, LineSource::Line),
            cmd(trail_entity, LineSource::Trail),
        ],
    };

    let mut next_handle = 10_u32;
    let mut recorded_writes = Vec::new();
    cache
        .sync_world::<()>(&world, Some(&both), |key, existing, capacity, memory, bytes| {
            recorded_writes.push((key, existing.copied(), capacity, memory, bytes.len()));
            let size = grown_capacity(bytes.len() as u64, capacity).unwrap_or(capacity);
            let handle = existing.copied().unwrap_or_else(|| {
                next_handle += 1;
                next_handle
            });
            Ok((handle, size))
        })
        .unwrap();

    assert_eq!(cache.draw_count(), 2);
    assert_eq!(recorded_writes.len(), 2);
    assert_eq!(recorded_writes[0].0, (line_entity, LineSource::Line));
    assert_eq!(recorded_writes[0].1, None);
    assert_eq!(recorded_writes[0].2, 0);
    assert_eq!(recorded_writes[0].3, MemoryIntent::CpuWriteOnce);
    assert_eq!(recorded_writes[1].0, (trail_entity, LineSource::Trail));
    assert_eq!(recorded_writes[1].3, MemoryIntent::CpuWriteOften);
    assert_eq!(cache.draws[0].handle, 11);
    assert_eq!(cache.draws[0].vertex_count, 6);
    assert_eq!(cache.draws[1].handle, 12);

    // A frame with unchanged revisions writes nothing.
    recorded_writes.clear();
    cache
        .sync_world::<()>(&world, Some(&both), |key, existing, capacity, memory, bytes| {
            recorded_writes.push((key, existing.copied(), capacity, memory, bytes.len()));
            Ok((0, capacity))
        })
        .unwrap();
    assert!(recorded_writes.is_empty());
    assert_eq!(cache.draw_count(), 2);

    // Rebuilding the trail uploads only the trail, reusing its slot capacity.
    {
        let mut trail = world.get_component_mut::<TrailRenderer>(trail_entity).unwrap();
        trail.state.ring_buffer.record(Vec3::Z, 2.0, 0.0);
        trail.rebuild_ribbon(Vec3::Z);
    }
    cache
        .sync_world::<()>(&world, Some(&both), |key, existing, capacity, memory, bytes| {
            recorded_writes.push((key, existing.copied(), capacity, memory, bytes.len()));
            let size = grown_capacity(bytes.len() as u64, capacity).unwrap_or(capacity);
            Ok((*existing.unwrap(), size))
        })
        .unwrap();
    assert_eq!(recorded_writes.len(), 1);
    assert_eq!(recorded_writes[0].0, (trail_entity, LineSource::Trail));
    assert_eq!(recorded_writes[0].1, Some(12));
    assert_eq!(cache.draws[1].vertex_count, 12);

    // Dropping the trail from draw lists evicts its cached slot.
    let line_only = LineDrawLists {
        transparent: vec![cmd(line_entity, LineSource::Line)],
    };
    cache
        .sync_world::<()>(&world, Some(&line_only), |_, _, _, _, _| {
            panic!("unchanged line must not upload")
        })
        .unwrap();
    assert_eq!(cache.draw_count(), 1);
    assert_eq!(cache.ribbons.len(), 1);

    // Re-adding the evicted trail allocates a fresh slot.
    recorded_writes.clear();
    cache
        .sync_world::<()>(&world, Some(&both), |key, existing, _capacity, memory, bytes| {
            recorded_writes.push((key, existing.copied(), 0, memory, bytes.len()));
            next_handle += 1;
            Ok((next_handle, bytes.len() as u64))
        })
        .unwrap();
    assert_eq!(recorded_writes.len(), 1);
    assert_eq!(recorded_writes[0].1, None);
    assert_eq!(cache.draw_count(), 2);

    // Clearing drops active draws and cached slots while items are present.
    cache.clear();
    assert_eq!(cache.draw_count(), 0);
    assert!(cache.ribbons.is_empty());

    // Passing no draw lists clears active draws and evicts cached slots.
    cache
        .sync_world::<()>(&world, Some(&both), |key, existing, _capacity, memory, bytes| {
            recorded_writes.push((key, existing.copied(), 0, memory, bytes.len()));
            next_handle += 1;
            Ok((next_handle, bytes.len() as u64))
        })
        .unwrap();
    assert_eq!(cache.draw_count(), 2);
    cache
        .sync_world::<()>(&world, None, |_, _, _, _, _| panic!("no lists means no uploads"))
        .unwrap();
    assert_eq!(cache.draw_count(), 0);
    assert!(cache.ribbons.is_empty());
}
