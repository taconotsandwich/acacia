use super::*;

use crate::instance::{
    UiBackgroundImageLayout, UiBackgroundPositionAxis, UiBackgroundRepeatStyle, UiBackgroundSize,
    UiImageGpuInstance, UiImageLength, UiObjectFit, UiObjectImageLayout,
};

const CENTRE: [UiBackgroundPositionAxis; 2] = [
    UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
    UiBackgroundPositionAxis::Offset(UiImageLength::Percent(50.0)),
];

fn object(fit: UiObjectFit) -> UiObjectImageLayout {
    UiObjectImageLayout {
        fit,
        position: CENTRE,
    }
}

fn quad_of(area: [f32; 2], placement: UiImagePlacement) -> UiImageDrawInstance {
    UiImageDrawInstance {
        instance: UiTextInstance {
            position: [10.0, 20.0],
            size: area,
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0; 4],
        },
        placement,
    }
}

/// Resolve one quad of `area` against a source whose own pixels are `natural`.
fn resolve(placement: UiImagePlacement, area: [f32; 2], natural: [f32; 2]) -> UiImageGpuInstance {
    resolve_through(placement, area, natural, None)
}

/// [`resolve`], with the quad's batch drawn through `transform`.
fn resolve_through(
    placement: UiImagePlacement,
    area: [f32; 2],
    natural: [f32; 2],
    transform: Option<[f32; 16]>,
) -> UiImageGpuInstance {
    resolve_onto(placement, area, natural, transform, UiPixelGrid::CANVAS)
}

/// [`resolve_through`], with the batch drawn into an attachment on `grid`.
fn resolve_onto(
    placement: UiImagePlacement,
    area: [f32; 2],
    natural: [f32; 2],
    transform: Option<[f32; 16]>,
    grid: UiPixelGrid,
) -> UiImageGpuInstance {
    let mut draw_list = UiDrawList::new();
    draw_list.image_instances = vec![quad_of(area, placement)];
    draw_list.batches = vec![UiBatch {
        transform,
        view_slot: u32::from(transform.is_some()),
        ..image_batch("image", 0, 1)
    }];
    let mut resolved = HashMap::new();
    resolved.insert(
        UiImageSource::Asset("image".to_string()),
        ResolvedUiImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: natural,
        },
    );
    let mut output = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &resolved, &HashMap::new(), &[grid], &mut output);
    output[0]
}

fn fitted(fit: UiObjectFit, area: [f32; 2], natural: [f32; 2]) -> UiImageGpuInstance {
    let layout = object(fit);
    let placement = UiImagePlacement::Object(layout);
    let mut logical = UiImageGpuInstance::direct(quad_of(area, placement).instance);
    super::super::fit::resolve_object_image_layout(&mut logical, layout, natural);
    assert_eq!(layout.position_offset(natural, area), logical.tile_origin);
    resolve(placement, area, natural)
}

#[test]
fn fill_stretches_to_the_quad_and_ignores_the_sources_proportions() {
    let instance = fitted(UiObjectFit::Fill, [100.0, 50.0], [200.0, 200.0]);
    assert_eq!(instance.tile_size, [100.0, 50.0]);
    assert_eq!(instance.tile_origin, [0.0, 0.0]);
}

#[test]
fn contain_letterboxes_so_the_whole_image_shows() {
    let instance = fitted(UiObjectFit::Contain, [100.0, 100.0], [200.0, 100.0]);
    assert_eq!(instance.tile_size, [100.0, 50.0]);
    // Centred: the box leaves 50px over, half of it above.
    assert_eq!(instance.tile_origin, [0.0, 25.0]);
}

#[test]
fn cover_fills_the_quad_and_lets_the_overflow_clip() {
    let instance = fitted(UiObjectFit::Cover, [100.0, 100.0], [200.0, 100.0]);
    assert_eq!(instance.tile_size, [200.0, 100.0]);
    // A tile wider than its quad starts outside it; the quad clips the rest.
    assert_eq!(instance.tile_origin, [-50.0, 0.0]);
}

#[test]
fn none_keeps_the_sources_own_pixel_size() {
    let instance = fitted(UiObjectFit::None, [100.0, 100.0], [40.0, 20.0]);
    assert_eq!(instance.tile_size, [40.0, 20.0]);
    assert_eq!(instance.tile_origin, [30.0, 40.0]);
}

#[test]
fn scale_down_shrinks_a_large_source_and_leaves_a_small_one_alone() {
    let large = fitted(UiObjectFit::ScaleDown, [100.0, 100.0], [200.0, 100.0]);
    assert_eq!(large.tile_size, [100.0, 50.0]);
    let small = fitted(UiObjectFit::ScaleDown, [100.0, 100.0], [40.0, 20.0]);
    assert_eq!(small.tile_size, [40.0, 20.0]);
}

/// An image still loading, or a surface that has produced no frame, has no
/// proportions to preserve. Every fit falls back to the quad, which is what
/// the engine drew before fitting existed, so nothing jumps while it waits.
#[test]
fn a_source_with_no_pixels_yet_fits_to_the_quad() {
    for fit in [
        UiObjectFit::Fill,
        UiObjectFit::Contain,
        UiObjectFit::Cover,
        UiObjectFit::None,
        UiObjectFit::ScaleDown,
    ] {
        let instance = fitted(fit, [100.0, 60.0], [0.0, 0.0]);
        assert_eq!(instance.tile_size, [100.0, 60.0], "{fit:?}");
        assert_eq!(instance.tile_origin, [0.0, 0.0], "{fit:?}");
    }
}

/// `object-position`'s percentage is a fraction of the space the fitted box
/// leaves over, so `0%` sits flush against the near edge and `100%` against
/// the far one whatever the box's size.
#[test]
fn object_position_places_the_fitted_box_in_the_leftover_space() {
    let placement = UiImagePlacement::Object(UiObjectImageLayout {
        fit: UiObjectFit::Contain,
        position: [
            UiBackgroundPositionAxis::Offset(UiImageLength::Percent(0.0)),
            UiBackgroundPositionAxis::Offset(UiImageLength::Percent(100.0)),
        ],
    });
    let instance = resolve(placement, [100.0, 100.0], [200.0, 100.0]);
    assert_eq!(instance.tile_size, [100.0, 50.0]);
    assert_eq!(instance.tile_origin, [0.0, 50.0]);
}

/// An edge offset is measured from the edge it names, against the whole quad.
#[test]
fn object_position_measures_an_edge_offset_from_that_edge() {
    let placement = UiImagePlacement::Object(UiObjectImageLayout {
        fit: UiObjectFit::None,
        position: [
            UiBackgroundPositionAxis::Start(UiImageLength::Px(8.0)),
            UiBackgroundPositionAxis::End(UiImageLength::Px(4.0)),
        ],
    });
    let instance = resolve(placement, [100.0, 100.0], [40.0, 20.0]);
    assert_eq!(instance.tile_origin, [8.0, 76.0]);
}

/// Replaced content is one image, not a pattern: nothing repeats and nothing
/// is spaced, so what the fit leaves uncovered stays uncovered.
#[test]
fn replaced_content_never_repeats_or_spaces() {
    let instance = fitted(UiObjectFit::Contain, [100.0, 100.0], [200.0, 100.0]);
    assert_eq!(instance.repeat_mode, [0, 0]);
    assert_eq!(instance.tile_spacing, [0.0, 0.0]);
}

/// The plan's "one resolver": `background-size: cover` and `object-fit: cover`
/// are the same two words and must be the same code, so a background image and
/// a replaced image can never disagree about what covering is.
#[test]
fn covering_means_the_same_thing_for_a_background_and_a_replaced_image() {
    let area = [120.0, 90.0];
    let natural = [200.0, 100.0];
    let background = UiImagePlacement::Background(UiBackgroundImageLayout {
        size: UiBackgroundSize::Cover,
        position: CENTRE,
        repeat: [
            UiBackgroundRepeatStyle::NoRepeat,
            UiBackgroundRepeatStyle::NoRepeat,
        ],
    });
    let as_background = resolve(background, area, natural);
    let as_object = fitted(UiObjectFit::Cover, area, natural);
    assert_eq!(as_background.tile_size, as_object.tile_size);
    assert_eq!(as_background.tile_origin, as_object.tile_origin);
}

/// A package's attached surface reaches the instance pass as an ordinary
/// source with a natural size, so it is fitted by the same code that fits a
/// catalog image rather than being stretched for want of one.
#[test]
fn an_attached_surface_is_fitted_like_any_other_image() {
    let source = UiImageSource::Dynamic(crate::UiDynamicSourceId::new(
        acacia_window::WindowId(1),
        acacia_ui_api::UiElementId::new(4, 1),
    ));
    let mut draw_list = UiDrawList::new();
    draw_list.image_instances = vec![quad_of(
        [100.0, 100.0],
        UiImagePlacement::Object(object(UiObjectFit::Contain)),
    )];
    draw_list.batches = vec![UiBatch {
        kind: BatchKind::Image,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: Some(source.clone()),
        image_sampler: UiImageSampler::default(),
        transform: None,
        view_slot: 0,
    }];
    let mut resolved = HashMap::new();
    resolved.insert(
        source,
        ResolvedUiImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [320.0, 180.0],
        },
    );
    let mut output = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &resolved, &HashMap::new(), &[], &mut output);
    // Contain makes it 100 x 56.25 at 21.875 down, which whole pixels round
    // to 56 rows from the 22nd.
    assert_eq!(output[0].tile_size, [100.0, 56.0]);
    assert_eq!(output[0].tile_origin, [0.0, 22.0]);
}

/// The shader keeps a pixel by where its centre falls against the image's
/// box, and the two triangles of a quad each work that centre out for
/// themselves. A 100 px image centred in 101 px has its left edge on the
/// centre of the quad's first column, where one triangle kept the column and
/// the other dropped it. On whole pixels no edge is on a centre.
#[test]
fn a_centred_image_lands_on_whole_pixels() {
    assert_eq!(
        object(UiObjectFit::Contain).position_offset([100.0, 100.0], [101.0, 100.0]),
        [0.5, 0.0]
    );
    let instance = fitted(UiObjectFit::Contain, [101.0, 100.0], [100.0, 100.0]);
    assert_eq!(instance.tile_origin, [1.0, 0.0]);
    assert_eq!(instance.tile_size, [100.0, 100.0]);
}

/// The pixels are the canvas's, which a scaled batch does not share with the
/// space its instances are built in, so the box is rounded where it is drawn.
#[test]
fn a_scaled_image_lands_on_whole_pixels_where_it_is_drawn() {
    let instance = resolve_through(
        UiImagePlacement::Object(object(UiObjectFit::Contain)),
        [101.0, 100.0],
        [100.0, 100.0],
        Some(affine([2.0, 0.0, 0.0, 2.0, 0.25, 0.0])),
    );
    let drawn = |local: f32| (instance.position[0] + local) * 2.0 + 0.25;
    assert_eq!(drawn(instance.tile_origin[0]), 21.0);
    assert_eq!(
        drawn(instance.tile_origin[0] + instance.tile_size[0]),
        221.0
    );
}

/// A layout pixel is a whole pixel of the window only at a whole scale
/// factor. At 1.25, a 32 px image centred in 39 starts at 13.5 layout pixels,
/// which whole layout pixels round to 14: 17.5 window pixels, on a centre
/// again. On the window's own grid it starts 17 pixels in and is 40 wide.
#[test]
fn a_centred_image_lands_on_whole_pixels_of_a_window_at_a_fractional_scale() {
    let grid = UiPixelGrid {
        scale: [1.25; 2],
        offset: [0.0; 2],
    };
    let instance = resolve_onto(
        UiImagePlacement::Object(object(UiObjectFit::Contain)),
        [39.0, 32.0],
        [32.0, 32.0],
        None,
        grid,
    );
    let drawn = |local: f32| (instance.position[0] + local) * 1.25;
    let near = drawn(instance.tile_origin[0]);
    let far = drawn(instance.tile_origin[0] + instance.tile_size[0]);
    assert!(
        (near - 17.0).abs() < 1e-4 && (far - 57.0).abs() < 1e-4,
        "drawn from {near} to {far}"
    );
}

/// A turned image's edges cross the pixels at an angle, so there are no whole
/// pixels for its box to land on, and it stays where the fit put it.
#[test]
fn a_turned_image_stays_where_the_fit_put_it() {
    let instance = resolve_through(
        UiImagePlacement::Object(object(UiObjectFit::Contain)),
        [101.0, 100.0],
        [100.0, 100.0],
        Some(affine([0.0, 1.0, -1.0, 0.0, 0.0, 0.0])),
    );
    assert_eq!(instance.tile_origin, [0.5, 0.0]);
    assert_eq!(instance.tile_size, [100.0, 100.0]);
}

/// A box tilted out of the plane is foreshortened unevenly across its width,
/// so no row of pixels runs along it either.
#[test]
fn a_tilted_image_stays_where_the_fit_put_it() {
    let instance = resolve_through(
        UiImagePlacement::Object(object(UiObjectFit::Contain)),
        [101.0, 100.0],
        [100.0, 100.0],
        Some(tilted()),
    );
    assert_eq!(instance.tile_origin, [0.5, 0.0]);
    assert_eq!(instance.tile_size, [100.0, 100.0]);
}

/// A nine-slice quad is authored geometry: the builder already decided where
/// every piece goes, so no placement may move it.
#[test]
fn authored_geometry_is_left_exactly_as_it_was_painted() {
    let instance = resolve(UiImagePlacement::Authored, [100.0, 60.0], [40.0, 20.0]);
    assert_eq!(instance.tile_origin, [0.0, 0.0]);
    assert_eq!(instance.tile_size, [100.0, 60.0]);
    assert_eq!(instance.repeat_mode, [0, 0]);
}

/// [`resolve`] for a planar source whose owner drew its last frame through
/// `transform`, over the authored quad a video hands paint.
fn resolve_planar(area: [f32; 2], transform: [f32; 6]) -> UiImageGpuInstance {
    let source = UiImageSource::Dynamic(crate::UiDynamicSourceId::new(
        acacia_window::WindowId(1),
        acacia_ui_api::UiElementId::new(4, 1),
    ));
    let mut draw_list = UiDrawList::new();
    draw_list.image_instances = vec![quad_of(area, UiImagePlacement::Authored)];
    draw_list.batches = vec![UiBatch {
        image_source: Some(source.clone()),
        ..image_batch("frame", 0, 1)
    }];
    let frame = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [40.0, 40.0],
    };
    let resolved = HashMap::from([(source.clone(), frame)]);
    let transforms = HashMap::from([(source, transform)]);
    let mut output = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &resolved, &transforms, &[], &mut output);
    output[0]
}

/// The plane coordinates the near and far corners of `instance`'s box are
/// sampled at.
fn plane_corners(instance: UiImageGpuInstance, transform: [f32; 6]) -> [[f32; 2]; 2] {
    let [m0, m1, m2, m3, m4, m5] = transform;
    [instance.uv_min, instance.uv_max].map(|[x, y]| [m0 * x + m2 * y + m4, m1 * x + m3 * y + m5])
}

fn assert_corners(instance: UiImageGpuInstance, transform: [f32; 6], expected: [[f32; 2]; 2]) {
    let corners = plane_corners(instance, transform);
    let close = corners
        .iter()
        .flatten()
        .zip(expected.iter().flatten())
        .all(|(corner, expected)| (corner - expected).abs() < 1e-5);
    assert!(close, "corners {corners:?}, expected {expected:?}");
}

/// A planar frame is fitted by its owner, which folds the fit into the
/// transform from quad to plane and hands paint a quad to leave alone, so the
/// picture's box is wherever that transform reaches the plane. Centred in
/// 101 px, a 100 px picture starts half a pixel in, where the shader's two
/// triangles disagreed about the first column. The box lands on whole pixels
/// like any fitted image's, and the plane spans it edge to edge.
#[test]
fn a_planar_picture_lands_on_whole_pixels() {
    let area = [101.0, 100.0];
    let transform = object(UiObjectFit::Contain).sample_transform([100.0, 100.0], area);
    let instance = resolve_planar(area, transform);
    assert_eq!(instance.tile_origin, [1.0, 0.0]);
    assert_eq!(instance.tile_size, [100.0, 100.0]);
    assert_corners(instance, transform, [[0.0, 0.0], [1.0, 1.0]]);
}

/// A quarter turn has the quad's width drive the plane's height. The box is
/// the picture's all the same, on whole pixels.
#[test]
fn a_quarter_turned_planar_picture_lands_on_whole_pixels() {
    let fitted = object(UiObjectFit::Contain).sample_transform([100.0, 100.0], [101.0, 100.0]);
    // The plane's x runs up the quad from its bottom edge, and its y across
    // it from the left.
    let transform = [0.0, fitted[0], -1.0, 0.0, 1.0, fitted[4]];
    let instance = resolve_planar([101.0, 100.0], transform);
    assert_eq!(instance.tile_origin, [1.0, 0.0]);
    assert_eq!(instance.tile_size, [100.0, 100.0]);
    assert_corners(instance, transform, [[1.0, 0.0], [0.0, 1.0]]);
}

/// A plane turned other than by quarter turns crosses the quad at an angle,
/// leaving no box for whole pixels to round, so the quad stays as painted.
#[test]
fn a_planar_picture_turned_at_an_angle_keeps_its_quad() {
    let transform = [0.6, 0.8, -0.8, 0.6, 0.5, 0.0];
    let instance = resolve_planar([101.0, 100.0], transform);
    assert_eq!(instance.tile_origin, [0.0, 0.0]);
    assert_eq!(instance.tile_size, [101.0, 100.0]);
    assert_eq!((instance.uv_min, instance.uv_max), ([0.0, 0.0], [1.0, 1.0]));
}
