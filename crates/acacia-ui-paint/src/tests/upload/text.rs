use super::*;
use crate::UiRectInstance;
use crate::upload::text::resolve_text_instances_into;

fn label(scale: f32, transform: Option<[f32; 16]>) -> (UiDrawList, UiGpuUploadScratch) {
    let mut list = UiDrawList::new();
    let baseline = 10.4 + 12.3;
    list.text_instances.push(UiTextInstance {
        position: [4.25, baseline - 10.0 / scale],
        size: [8.0 / scale, 10.0 / scale],
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        color: [1.0; 4],
    });
    list.text_baselines.insert(0, baseline);
    for (top, height) in [(10.4, 16.0), (10.4, 16.0), (baseline + 1.3, 1.0), (0.0, 40.0)] {
        list.rect_instances
            .push(UiRectInstance::solid([4.25, top], [1.0, height], [1.0; 4]));
    }
    for index in 0..3 {
        list.rect_baselines.insert(index, baseline);
    }
    for (kind, count) in [(BatchKind::Text, 1), (BatchKind::Rect, 4)] {
        list.batches.push(UiBatch {
            kind,
            instance_start: 0,
            instance_count: count,
            clip: ClipId::ROOT,
            image_source: None,
            image_sampler: Default::default(),
            transform,
            view_slot: u32::from(transform.is_some()),
        });
    }
    let scratch = UiGpuUploadScratch {
        pixel_grids: vec![
            UiPixelGrid {
                scale: [scale; 2],
                offset: [3.2, 5.35]
            };
            2
        ],
        ..Default::default()
    };
    (list, scratch)
}

#[test]
fn label_quads_have_whole_physical_baselines_at_every_window_scale() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for transform in [None, Some(affine([1.0, 0.0, 0.0, 1.0, 0.25, 0.4]))] {
            let (list, mut scratch) = label(scale, transform);
            resolve_text_instances_into(&World::new(), &list, &mut scratch);
            let glyph = scratch.resolved_text_instances[0];
            let y_offset = transform.map_or(0.0, |matrix| matrix[13]);
            let baseline = (glyph.position[1] + 10.0 / scale + y_offset) * scale + 5.35;
            assert!((baseline - baseline.round()).abs() < 0.00001, "{scale}: {baseline}");
            assert_eq!(glyph.position[0], list.text_instances[0].position[0]);
            assert_eq!(glyph.size, list.text_instances[0].size);
        }
    }
}

#[test]
fn caret_selection_and_underline_receive_the_glyph_lines_correction() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let (list, mut scratch) = label(scale, None);
        resolve_text_instances_into(&World::new(), &list, &mut scratch);
        let delta = scratch.resolved_text_instances[0].position[1] - list.text_instances[0].position[1];
        assert!(delta.abs() > 0.01);
        for index in 0..3 {
            let rect = scratch.resolved_rect_instances[index];
            let original = list.rect_instances[index];
            assert!((rect.position[1] - original.position[1] - delta).abs() < 0.00001);
            assert_eq!(rect.position[0], original.position[0]);
            assert_eq!(rect.size, original.size);
        }
        assert_eq!(
            scratch.resolved_rect_instances[3].position,
            list.rect_instances[3].position
        );
        resolve_text_instances_into(&World::new(), &list, &mut scratch);
        assert_eq!(
            scratch.resolved_text_instances[0].position[1],
            list.text_instances[0].position[1] + delta
        );
    }
}

#[test]
fn rect_borders_resolve_per_side_styles_and_colors_during_upload() {
    let mut list = UiDrawList::new();
    list.rect_instances.push(UiRectInstance::border_ring(
        [10.0, 10.0],
        [40.0, 30.0],
        [1.0, 1.0, 1.0, 1.0],
        [6.0; 4],
        [3.0; 4],
    ));
    list.rect_borders.insert(
        0,
        crate::UiRectBorder::per_side(
            [
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0, 1.0],
                [1.0, 1.0, 0.0, 1.0],
            ],
            [
                crate::UiBorderStyle::Solid,
                crate::UiBorderStyle::Dotted,
                crate::UiBorderStyle::Dashed,
                crate::UiBorderStyle::Double,
            ],
        ),
    );
    let mut scratch = UiGpuUploadScratch::default();
    resolve_text_instances_into(&World::new(), &list, &mut scratch);
    assert_eq!(scratch.resolved_rect_instances[0].border_styles, [0, 1, 2, 3]);
    assert_eq!(
        scratch.resolved_rect_instances[0].border_colors[1],
        [0.0, 1.0, 0.0, 1.0]
    );
}

#[test]
fn lines_in_one_batch_snap_their_own_baselines() {
    let (mut list, mut scratch) = label(1.25, None);
    let mut second = list.text_instances[0];
    second.position[1] += 16.3;
    list.text_instances.push(second);
    list.text_baselines.insert(1, list.text_baselines[&0] + 16.3);
    list.batches[0].instance_count = 2;
    resolve_text_instances_into(&World::new(), &list, &mut scratch);
    for glyph in &scratch.resolved_text_instances {
        let baseline = (glyph.position[1] + 10.0 / 1.25) * 1.25 + 5.35;
        assert!((baseline - baseline.round()).abs() < 0.00001);
    }
}

#[test]
fn rotated_skewed_nonuniform_and_tilted_text_retains_its_placement() {
    for transform in [
        [0.0, 1.0, -1.0, 0.0, 0.0, 0.4],
        [1.0, 0.2, 0.0, 1.0, 0.0, 0.4],
        [1.0, 0.0000001, 0.0, 1.0, 0.0, 0.4],
        [1.0, 0.0, 0.0, 2.0, 0.0, 0.4],
    ]
    .map(affine)
    .into_iter()
    .chain([tilted()])
    {
        let (list, mut scratch) = label(1.25, Some(transform));
        resolve_text_instances_into(&World::new(), &list, &mut scratch);
        assert_eq!(
            scratch.resolved_text_instances[0].position,
            list.text_instances[0].position
        );
        assert_eq!(
            scratch.resolved_rect_instances[0].position,
            list.rect_instances[0].position
        );
    }
}

#[cfg(feature = "dimension-2d")]
#[test]
fn world_label_baselines_follow_each_outputs_projection_and_viewport() {
    use acacia_render::{CurrentRenderView, RenderViewSpace, ScreenSize};
    let mut world = World::new();
    world.register_component::<acacia_ecs::GlobalTransform2D>("GlobalTransform2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_ecs::GlobalTransform2D::identity());
    world.insert_resource(ScreenSize { width: 64, height: 64 });
    let mut providers = acacia_render::CameraViewportProviders::new();
    providers.register_viewport_provider(|world, viewports| {
        let camera = world.resource::<CurrentRenderView>().entity.unwrap();
        viewports.insert(
            camera,
            acacia_render::CameraViewport {
                x: 0.125,
                y: 0.0625,
                width: 0.75,
                height: 0.75,
            },
        );
    });
    world.insert_resource(providers);
    let entry = UiCanvasDrawEntry {
        entity,
        world_placement: Some(entity),
        layout_size: [64.0; 2],
        world_size: [2.0; 2],
        pixels_per_unit: 32.0,
        batch_count: 2,
        ..entry_with_view(0)
    };
    world.insert_resource(UiWorldSpaceDrawList {
        entries: vec![entry.clone()],
    });
    let (list, mut scratch) = label(1.0, None);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        world.insert_resource(CurrentRenderView::new(
            Some(entity),
            RenderViewSpace::World2D,
            glam::Mat4::from_scale_rotation_translation(
                glam::Vec3::new(scale, scale, 1.0),
                glam::Quat::IDENTITY,
                glam::Vec3::new(0.1, -0.075, 0.0),
            ),
            glam::Quat::IDENTITY,
            None,
        ));
        batch_pixel_grids_into(&world, &list, &[], &mut scratch.pixel_grids);
        crate::upload::pixels::place_text_grids(&world, &mut scratch.pixel_grids);
        let grid = crate::renderer::world_ui_pixel_grid(&world, &entry).unwrap();
        assert_eq!(grid.scale, [scale * 0.75; 2]);
        let expected_y_offset = 4.0 + 24.0 * (1.0 - scale + 0.075);
        assert!((grid.offset[1] - expected_y_offset).abs() < 0.00001);
        resolve_text_instances_into(&world, &list, &mut scratch);
        let baseline = (scratch.resolved_text_instances[0].position[1] + 10.0) * grid.scale[1] + grid.offset[1];
        assert!((baseline - baseline.round()).abs() < 0.00001, "{scale}: {baseline}");
    }
    let mut targets = acacia_gpu::RenderTextureRegistry::new();
    let target = targets
        .create(128, 128, acacia_gpu::RenderTextureFormat::Default)
        .unwrap();
    world.insert_resource(targets);
    world.resource_mut::<CurrentRenderView>().target_texture = Some(target.to_bits());
    assert_eq!(
        crate::renderer::world_ui_pixel_grid(&world, &entry).unwrap().scale,
        [3.0; 2]
    );
    world.resource_mut::<CurrentRenderView>().view_projection = glam::Mat4::from_rotation_z(0.3);
    // Even a layer's orthographic surface must not hide the world rotation.
    scratch.pixel_grids.fill(UiPixelGrid::CANVAS);
    resolve_text_instances_into(&world, &list, &mut scratch);
    assert_eq!(
        scratch.resolved_text_instances[0].position,
        list.text_instances[0].position
    );
}

#[test]
fn text_uses_final_target_rows_when_a_layer_rasterizes_at_reduced_density() {
    let (list, mut scratch) = label(1.0, None);
    scratch.pixel_grids.fill(UiPixelGrid {
        scale: [0.5; 2],
        offset: [-2.0, -3.0],
    });
    let mut world = World::new();
    world.insert_resource(UiOverlayDrawList {
        entries: vec![UiCanvasDrawEntry {
            layout_size: [64.0; 2],
            screen_rect: Some([8, 4, 80, 80]),
            batch_count: 2,
            ..entry_with_view(0)
        }],
    });
    crate::upload::pixels::place_text_grids(&world, &mut scratch.pixel_grids);
    resolve_text_instances_into(&world, &list, &mut scratch);
    let baseline = (scratch.resolved_text_instances[0].position[1] + 10.0) * 1.25 + 4.0;
    assert!((baseline - baseline.round()).abs() < 0.00001);
}

#[test]
fn sdf_text_passes_px_range_to_gpu_and_skips_baseline_pixel_snapping() {
    let (mut list, mut scratch) = label(1.25, None);
    list.text_sdf_ranges.insert(0, 12.0);
    resolve_text_instances_into(&World::new(), &list, &mut scratch);
    let gpu = scratch.resolved_text_instances[0];
    assert_eq!(gpu.sdf_params, [12.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        gpu.position, list.text_instances[0].position,
        "SDF glyphs preserve geometric placement without physical baseline snapping"
    );
}
