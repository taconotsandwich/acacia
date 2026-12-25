use acacia_rhi::{TextureFormat, TextureUsages};

use super::*;
use crate::frame_target::FrameTargetDescriptor;
use crate::timestamp_test_support::Fixture;
use crate::{ColorVisionDeficiency, ColorVisionFilter, ColorVisionMode};

const KINDS: [FrameTargetKind; 6] = [
    FrameTargetKind::Swapchain,
    FrameTargetKind::EditorViewport,
    FrameTargetKind::GameView,
    FrameTargetKind::Picking,
    FrameTargetKind::Thumbnail,
    FrameTargetKind::Test,
];

fn shown(kind: FrameTargetKind) -> bool {
    matches!(
        kind,
        FrameTargetKind::Swapchain | FrameTargetKind::GameView | FrameTargetKind::Test
    )
}

/// A world with a device and a texture store, without shaders.
fn device_world() -> (World, Fixture) {
    let fixture = Fixture::with_resources();
    let mut world = World::new();
    world.insert_resource(fixture.gpu.clone());
    world.insert_resource(TextureStore::new());
    world.insert_resource(ColorVision::default());
    world.insert_resource(Graphics::default());
    (world, fixture)
}

fn target(world: &mut World, kind: FrameTargetKind, width: u32, height: u32, format: TextureFormat) -> FrameTarget {
    let gpu = world.resource::<GpuDevice>().clone();
    let mut textures = world.resource_mut::<TextureStore>();
    FrameTargetDescriptor::new(kind, "output_stage_test", width, height, format).create(&gpu, &mut textures)
}

fn set_brightness(world: &mut World, brightness: f32) {
    world.resource_mut::<Graphics>().set_brightness(brightness).unwrap();
}

fn simulated_deuteranopia() -> ColorVisionFilter {
    ColorVisionFilter {
        deficiency: ColorVisionDeficiency::Deuteranopia,
        mode: ColorVisionMode::Simulate,
        strength: 1.0,
    }
}

fn stage_textures(world: &World) -> Vec<(u32, u32, TextureFormat)> {
    world.get_resource::<OutputStage>().map_or_else(Vec::new, |stage| {
        stage
            .textures
            .iter()
            .map(|entry| (entry.width, entry.height, entry.format))
            .collect()
    })
}

#[test]
fn a_frame_goes_straight_to_its_target_while_the_stage_draws_nothing() {
    let (mut world, _fixture) = device_world();
    for kind in KINDS {
        let target = target(&mut world, kind, 8, 8, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(stage_filter(&world, &target), None, "{kind:?}");
        assert!(begin(&mut world, &target).is_none(), "{kind:?}");
    }
    assert!(world.get_resource::<OutputStage>().is_none());
}

#[test]
fn only_the_frames_a_player_sees_are_drawn_through_the_stage() {
    let (mut world, _fixture) = device_world();
    set_brightness(&mut world, 2.0);
    for kind in KINDS {
        let target = target(&mut world, kind, 8, 8, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(stage_filter(&world, &target).is_some(), shown(kind), "{kind:?}");
    }
}

#[test]
fn a_multisampled_target_goes_straight_to_its_target() {
    let (mut world, _fixture) = device_world();
    set_brightness(&mut world, 2.0);
    let mut target = target(
        &mut world,
        FrameTargetKind::Swapchain,
        8,
        8,
        TextureFormat::Rgba8UnormSrgb,
    );
    target.sample_count = 4;
    assert_eq!(stage_filter(&world, &target), None);
}

#[test]
fn brightness_alone_draws_the_frame_through_the_identity_raised_to_its_inverse() {
    let (mut world, _fixture) = device_world();
    let target = target(
        &mut world,
        FrameTargetKind::Swapchain,
        8,
        8,
        TextureFormat::Rgba8UnormSrgb,
    );
    for (brightness, exponent) in [(2.0, 0.5), (0.5, 2.0), (1.25, 0.8)] {
        set_brightness(&mut world, brightness);
        assert_eq!(
            stage_filter(&world, &target),
            Some(StageFilter {
                matrix: IDENTITY,
                exponent
            }),
            "{brightness}"
        );
    }
}

#[test]
fn the_players_color_vision_choice_lies_over_the_authored_filter() {
    let (mut world, _fixture) = device_world();
    let target = target(
        &mut world,
        FrameTargetKind::GameView,
        8,
        8,
        TextureFormat::Rgba8UnormSrgb,
    );
    let authored = simulated_deuteranopia();
    world.insert_resource(AcaciaRenderPipelineAsset {
        color_vision: authored,
        ..AcaciaRenderPipelineAsset::default()
    });
    assert_eq!(
        stage_filter(&world, &target),
        Some(StageFilter {
            matrix: authored.matrix().unwrap(),
            exponent: 1.0
        })
    );

    world.resource_mut::<ColorVision>().set_mode(Some(ColorVisionMode::Off));
    assert_eq!(stage_filter(&world, &target), None);

    world
        .resource_mut::<ColorVision>()
        .set_mode(Some(ColorVisionMode::Correct));
    world.resource_mut::<ColorVision>().set_strength(Some(0.5)).unwrap();
    set_brightness(&mut world, 2.0);
    let chosen = ColorVisionFilter {
        mode: ColorVisionMode::Correct,
        strength: 0.5,
        ..authored
    };
    assert_eq!(
        stage_filter(&world, &target),
        Some(StageFilter {
            matrix: chosen.matrix().unwrap(),
            exponent: 0.5
        })
    );
}

#[test]
fn a_world_without_the_choice_draws_the_authored_filter() {
    let (mut world, _fixture) = device_world();
    world.remove_resource::<ColorVision>();
    world.remove_resource::<Graphics>();
    let target = target(&mut world, FrameTargetKind::Test, 8, 8, TextureFormat::Rgba8UnormSrgb);
    assert_eq!(stage_filter(&world, &target), None);
    world.insert_resource(AcaciaRenderPipelineAsset {
        color_vision: simulated_deuteranopia(),
        ..AcaciaRenderPipelineAsset::default()
    });
    assert_eq!(
        stage_filter(&world, &target).map(|filter| filter.matrix),
        simulated_deuteranopia().matrix()
    );
}

#[test]
fn a_brightness_at_either_end_keeps_the_exponent_finite_and_normal() {
    for brightness in [1e-40, f32::from_bits(1), f32::MIN_POSITIVE / 4.0] {
        assert_eq!(
            brightness_exponent(brightness),
            f32::MAX,
            "{brightness:e} would give infinity"
        );
    }
    for brightness in [3.4e38, f32::MAX] {
        assert_eq!(
            brightness_exponent(brightness),
            f32::MIN_POSITIVE,
            "{brightness:e} would give a subnormal"
        );
    }
    assert!(brightness_exponent(1e-30).is_normal());
    assert_eq!(brightness_exponent(1e-30), 1e-30_f32.recip());
    assert_eq!(brightness_exponent(1.0), 1.0);
}

#[test]
fn the_output_pass_decodes_only_a_frame_without_an_srgb_view() {
    let filter = StageFilter {
        matrix: [[0.5, 0.25, 0.25], [0.125, 0.75, 0.125], [0.0, 0.0, 1.0]],
        exponent: 0.5,
    };
    for (format, encoded) in [
        (TextureFormat::Rgba8UnormSrgb, false),
        (TextureFormat::Bgra8UnormSrgb, false),
        (TextureFormat::Rgba8Unorm, true),
        (TextureFormat::Bgra8Unorm, true),
    ] {
        let output = output(&filter, format);
        assert_eq!(
            output,
            ColorMatrixOutput {
                rows: [[0.5, 0.25, 0.25, 0.0], [0.125, 0.75, 0.125, 0.0], [0.0, 0.0, 1.0, 0.0]],
                exponent: 0.5,
                encoded,
            },
            "{format:?}"
        );
        let uniform = output.to_uniform();
        assert_eq!(uniform.controls, [0.5, if encoded { 1.0 } else { 0.0 }, 0.0, 2.0]);
        assert_eq!([uniform.color_r, uniform.color_g, uniform.color_b], output.rows);
    }
}

#[test]
fn a_staged_frame_draws_into_a_texture_of_its_target_and_shares_its_record() {
    let (mut world, _fixture) = device_world();
    set_brightness(&mut world, 2.0);
    let target = target(
        &mut world,
        FrameTargetKind::Swapchain,
        48,
        24,
        TextureFormat::Bgra8Unorm,
    );
    let staged = begin(&mut world, &target).expect("the stage draws the frame");
    let redirected = staged.target();
    assert_ne!(redirected.texture, target.texture);
    assert_eq!(
        (
            redirected.kind,
            redirected.width,
            redirected.height,
            redirected.format,
            redirected.sample_count
        ),
        (target.kind, 48, 24, TextureFormat::Bgra8Unorm, 1)
    );
    assert_eq!(redirected.output_resource(), target.output_resource());
    let textures = world.resource::<TextureStore>();
    assert_eq!(textures.format(redirected.texture).unwrap(), TextureFormat::Bgra8Unorm);
    let size = textures.size(redirected.texture).unwrap();
    assert_eq!((size.width, size.height), (48, 24));
    assert_eq!(
        textures.usage(redirected.texture).unwrap(),
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
    );
    assert_eq!(textures.sample_count(redirected.texture).unwrap(), 1);
    assert!(staged.output.encoded);
    assert_eq!(staged.output.exponent, 0.5);

    assert_eq!(target.render_failure(), None);
    redirected.record_render_failure("drawn into the stage".into());
    assert_eq!(target.render_failure().as_deref(), Some("drawn into the stage"));
}

#[test]
fn frames_of_one_size_share_a_texture_and_another_size_gets_its_own() {
    let (mut world, _fixture) = device_world();
    set_brightness(&mut world, 2.0);
    let first = target(
        &mut world,
        FrameTargetKind::Swapchain,
        32,
        32,
        TextureFormat::Bgra8UnormSrgb,
    );
    let second = target(
        &mut world,
        FrameTargetKind::Swapchain,
        32,
        32,
        TextureFormat::Bgra8UnormSrgb,
    );
    let other_format = target(
        &mut world,
        FrameTargetKind::Swapchain,
        32,
        32,
        TextureFormat::Rgba8UnormSrgb,
    );
    let other_size = target(
        &mut world,
        FrameTargetKind::GameView,
        16,
        32,
        TextureFormat::Bgra8UnormSrgb,
    );
    let first = begin(&mut world, &first).unwrap().target.texture;
    let second = begin(&mut world, &second).unwrap().target.texture;
    let other_format = begin(&mut world, &other_format).unwrap().target.texture;
    let other_size = begin(&mut world, &other_size).unwrap().target.texture;
    assert_eq!(first, second);
    assert_ne!(first, other_format);
    assert_ne!(first, other_size);
    assert_ne!(other_format, other_size);
    assert_eq!(
        stage_textures(&world),
        [
            (32, 32, TextureFormat::Bgra8UnormSrgb),
            (32, 32, TextureFormat::Rgba8UnormSrgb),
            (16, 32, TextureFormat::Bgra8UnormSrgb)
        ]
    );
}

#[test]
fn the_stage_lets_go_of_its_texture_at_the_end_of_the_first_frame_that_drew_none_through_it() {
    let (mut world, _fixture) = device_world();
    set_brightness(&mut world, 2.0);
    let target = target(
        &mut world,
        FrameTargetKind::Swapchain,
        16,
        16,
        TextureFormat::Bgra8UnormSrgb,
    );
    let texture = begin(&mut world, &target).unwrap().target.texture;
    end_output_stage_frame(&mut world);
    assert!(world.resource::<TextureStore>().view(texture).is_ok());
    assert_eq!(stage_textures(&world), [(16, 16, TextureFormat::Bgra8UnormSrgb)]);

    set_brightness(&mut world, 1.0);
    assert!(begin(&mut world, &target).is_none());
    end_output_stage_frame(&mut world);
    assert!(world.resource::<TextureStore>().view(texture).is_err());
    assert!(world.get_resource::<OutputStage>().is_none());

    end_output_stage_frame(&mut world);
    assert!(world.get_resource::<OutputStage>().is_none());
}

#[test]
fn a_resize_draws_into_a_texture_of_the_new_size_and_the_old_one_goes_at_frame_end() {
    let (mut world, _fixture) = device_world();
    set_brightness(&mut world, 2.0);
    let before = target(
        &mut world,
        FrameTargetKind::Swapchain,
        64,
        64,
        TextureFormat::Bgra8UnormSrgb,
    );
    let old = begin(&mut world, &before).unwrap().target.texture;
    end_output_stage_frame(&mut world);

    let after = target(
        &mut world,
        FrameTargetKind::Swapchain,
        40,
        30,
        TextureFormat::Bgra8UnormSrgb,
    );
    let staged = begin(&mut world, &after).unwrap();
    let new = staged.target.texture;
    assert_ne!(new, old);
    let size = world.resource::<TextureStore>().size(new).unwrap();
    assert_eq!((size.width, size.height), (40, 30));
    end_output_stage_frame(&mut world);
    assert!(world.resource::<TextureStore>().view(old).is_err());
    assert!(world.resource::<TextureStore>().view(new).is_ok());
    assert_eq!(stage_textures(&world), [(40, 30, TextureFormat::Bgra8UnormSrgb)]);
}

#[test]
fn without_a_device_or_a_texture_store_the_frame_goes_straight_to_its_target() {
    for missing_device in [true, false] {
        let (mut world, _fixture) = device_world();
        set_brightness(&mut world, 2.0);
        let target = target(
            &mut world,
            FrameTargetKind::Swapchain,
            8,
            8,
            TextureFormat::Bgra8UnormSrgb,
        );
        if missing_device {
            world.remove_resource::<GpuDevice>();
        } else {
            world.remove_resource::<TextureStore>();
        }
        let missing = if missing_device { "device" } else { "textures" };
        assert!(begin(&mut world, &target).is_none(), "{missing}");
        end_output_stage_frame(&mut world);
        assert!(world.get_resource::<OutputStage>().is_none(), "{missing}");
    }
}

#[test]
fn a_stage_that_cannot_draw_records_why_on_its_frame() {
    let (mut world, _fixture) = device_world();
    set_brightness(&mut world, 2.0);
    let target = target(
        &mut world,
        FrameTargetKind::Swapchain,
        8,
        8,
        TextureFormat::Bgra8UnormSrgb,
    );
    let staged = begin(&mut world, &target).unwrap();
    finish(&mut world, staged, &target);
    let failure = target.render_failure().expect("the frame failed");
    assert!(failure.contains("ShaderVariantCache"), "{failure}");
}
