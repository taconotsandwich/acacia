use super::*;
use crate::UIRectInstance;
use crate::upload::text::resolve_text_instances_into;

fn label(scale: f32, transform: Option<[f32; 16]>) -> (UIDrawList, UIGpuUploadScratch) {
    let mut list = UIDrawList::new();
    let baseline = 10.4 + 12.3;
    list.text_instances.push(UITextInstance {
        position: [4.25, baseline - 10.0 / scale],
        size: [8.0 / scale, 10.0 / scale],
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        color: [1.0; 4],
    });
    list.text_baselines.insert(0, baseline);
    for (top, height) in [(10.4, 16.0), (10.4, 16.0), (baseline + 1.3, 1.0), (0.0, 40.0)] {
        list.rect_instances
            .push(UIRectInstance::solid([4.25, top], [1.0, height], [1.0; 4]));
    }
    for index in 0..3 {
        list.rect_baselines.insert(index, baseline);
    }
    for (kind, count) in [(BatchKind::Text, 1), (BatchKind::Rect, 4)] {
        list.batches.push(UIBatch {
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
    let scratch = UIGpuUploadScratch {
        pixel_grids: vec![
            UIPixelGrid {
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
    // The device pixel edges the fourth rectangle, 1px wide at 4.25 and 40px
    // tall at 0, lands on: its left, right, top and bottom, each the nearest
    // to where the grid puts it, halves up.
    for (scale, pixels) in [
        (1.0, [7.0, 8.0, 5.0, 45.0]),
        (1.25, [9.0, 10.0, 5.0, 55.0]),
        (1.5, [10.0, 11.0, 5.0, 65.0]),
        (2.0, [12.0, 14.0, 5.0, 85.0]),
    ] {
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
        // The rectangle no line owns is a box: its edges go to the nearest
        // pixel edges of the grid instead, which puts `local` at
        // `local * scale + offset`.
        let boxed = scratch.resolved_rect_instances[3];
        let [left, right, top, bottom] = pixels;
        let x = |pixel: f32| (pixel - 3.2) / scale;
        let y = |pixel: f32| (pixel - 5.35) / scale;
        assert_eq!(boxed.position, [x(left), y(top)], "{scale}");
        assert_eq!(boxed.size, [x(right) - x(left), y(bottom) - y(top)], "{scale}");
        resolve_text_instances_into(&World::new(), &list, &mut scratch);
        assert_eq!(
            scratch.resolved_text_instances[0].position[1],
            list.text_instances[0].position[1] + delta
        );
    }
}

#[test]
fn rect_borders_resolve_per_side_styles_and_colors_during_upload() {
    let mut list = UIDrawList::new();
    list.rect_instances.push(UIRectInstance::border_ring(
        [10.0, 10.0],
        [40.0, 30.0],
        [1.0, 1.0, 1.0, 1.0],
        [6.0; 4],
        [3.0; 4],
    ));
    list.rect_borders.insert(
        0,
        crate::UIRectBorder::per_side(
            [
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0, 1.0],
                [1.0, 1.0, 0.0, 1.0],
            ],
            [
                crate::UIBorderStyle::Solid,
                crate::UIBorderStyle::Dotted,
                crate::UIBorderStyle::Dashed,
                crate::UIBorderStyle::Double,
            ],
        ),
    );
    let mut scratch = UIGpuUploadScratch::default();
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
    world.register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_ecs::WorldTransform2D::identity());
    world.insert_resource(ScreenSize::new(64, 64));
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
    let entry = UICanvasDrawEntry {
        entity,
        world_placement: Some(entity),
        layout_size: [64.0; 2],
        world_size: [2.0; 2],
        pixels_per_unit: 32.0,
        batch_count: 2,
        ..entry_with_view(0)
    };
    world.insert_resource(UIWorldSpaceDrawList {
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
    let mut targets = acacia_gpu::RuntimeRenderTextureRegistry::new();
    let target = targets
        .create(128, 128, acacia_gpu::TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    world.insert_resource(targets);
    world.resource_mut::<CurrentRenderView>().target_texture = Some(target.value());
    assert_eq!(
        crate::renderer::world_ui_pixel_grid(&world, &entry).unwrap().scale,
        [3.0; 2]
    );
    world.resource_mut::<CurrentRenderView>().view_projection = glam::Mat4::from_rotation_z(0.3);
    // Even a layer's orthographic surface must not hide the world rotation.
    scratch.pixel_grids.fill(UIPixelGrid::CANVAS);
    resolve_text_instances_into(&world, &list, &mut scratch);
    assert_eq!(
        scratch.resolved_text_instances[0].position,
        list.text_instances[0].position
    );
}

#[test]
fn text_uses_final_target_rows_when_a_layer_rasterizes_at_reduced_density() {
    let (list, mut scratch) = label(1.0, None);
    scratch.pixel_grids.fill(UIPixelGrid {
        scale: [0.5; 2],
        offset: [-2.0, -3.0],
    });
    let mut world = World::new();
    world.insert_resource(UIOverlayDrawList {
        entries: vec![UICanvasDrawEntry {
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

/// A flat box batch: one solid rectangle per `[x, y, width, height]`.
fn boxes(rects: &[[f32; 4]], scale: f32) -> (UIDrawList, UIGpuUploadScratch) {
    let mut list = UIDrawList::new();
    for &[x, y, width, height] in rects {
        list.rect_instances
            .push(UIRectInstance::solid([x, y], [width, height], [1.0; 4]));
    }
    list.batches.push(UIBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: rects.len() as u32,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    let scratch = UIGpuUploadScratch {
        pixel_grids: vec![
            UIPixelGrid {
                scale: [scale; 2],
                offset: [0.0; 2],
            };
            1
        ],
        ..Default::default()
    };
    (list, scratch)
}

/// Three flex items that share a 100px row as thirds keep 33.333.. each in
/// layout; paint puts every edge on a whole device pixel, and each box starts
/// on the very pixel the one before it ends on, at one and at two device
/// pixels per layout pixel.
#[test]
fn flex_thirds_paint_on_whole_device_pixels_with_no_gap() {
    let third = 100.0f32 / 3.0;
    let row = [
        [0.0, 0.0, third, 20.0],
        [third, 0.0, third, 20.0],
        [2.0 * third, 0.0, third, 20.0],
    ];
    for (scale, lefts, widths) in [
        (1.0, [0.0, 33.0, 67.0], [33.0, 34.0, 33.0]),
        (2.0, [0.0, 33.5, 66.5], [33.5, 33.0, 33.5]),
    ] {
        let (list, mut scratch) = boxes(&row, scale);
        resolve_text_instances_into(&World::new(), &list, &mut scratch);
        let painted = &scratch.resolved_rect_instances;
        for (index, rect) in painted.iter().enumerate() {
            assert_eq!(rect.position, [lefts[index], 0.0], "{scale}: box {index}");
            assert_eq!(rect.size, [widths[index], 20.0], "{scale}: box {index}");
        }
        for pair in painted.windows(2) {
            assert_eq!(
                pair[0].position[0] + pair[0].size[0],
                pair[1].position[0],
                "{scale}: no gap and no overlap"
            );
        }
        assert_eq!(painted[2].position[0] + painted[2].size[0], 100.0, "{scale}");
    }
}

/// A box under a transform that turns it has no row of pixels to land on
/// and keeps the edges layout gave it.
#[test]
fn a_turned_box_keeps_its_fractional_edges() {
    let (mut list, mut scratch) = boxes(&[[10.4, 5.3, 20.3, 7.7]], 1.0);
    list.batches[0].transform = Some(affine([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]));
    resolve_text_instances_into(&World::new(), &list, &mut scratch);
    assert_eq!(scratch.resolved_rect_instances[0].position, [10.4, 5.3]);
    assert_eq!(scratch.resolved_rect_instances[0].size, [20.3, 7.7]);
}

#[test]
fn pixelated_text_snaps_horizontal_device_columns_while_smooth_text_keeps_subpixel_x() {
    let (smooth_list, mut smooth_scratch) = label(2.0, None);
    resolve_text_instances_into(&World::new(), &smooth_list, &mut smooth_scratch);
    assert_eq!(
        smooth_scratch.resolved_text_instances[0].position[0], smooth_list.text_instances[0].position[0],
        "smooth text keeps subpixel horizontal placement"
    );

    let (mut pixel_list, mut pixel_scratch) = label(2.0, None);
    pixel_list.batches[0].image_sampler = UIImageSampler::Pixelated;
    resolve_text_instances_into(&World::new(), &pixel_list, &mut pixel_scratch);
    let resolved_x = pixel_scratch.resolved_text_instances[0].position[0];
    let grid = pixel_scratch.pixel_grids[0];
    let physical_x = resolved_x * grid.scale[0] + grid.offset[0];
    assert!(
        (physical_x - physical_x.round()).abs() < 0.0001,
        "pixelated text x must land on a whole physical column, got {physical_x}"
    );
}
