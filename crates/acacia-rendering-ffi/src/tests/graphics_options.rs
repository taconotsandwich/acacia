use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

fn world_with_options() -> World {
    let mut world = World::new();
    world.insert_resource(Graphics::default());
    world
}

fn render_scale() -> f32 {
    let mut scale = -1.0;
    assert_eq!(acacia_graphics_get_render_scale((&mut scale).into()), StatusCode::Ok);
    scale
}

fn msaa_sample_count() -> u32 {
    let mut count = u32::MAX;
    assert_eq!(
        acacia_graphics_get_msaa_sample_count((&mut count).into()),
        StatusCode::Ok
    );
    count
}

fn brightness() -> f32 {
    let mut brightness = -1.0;
    assert_eq!(acacia_graphics_get_brightness((&mut brightness).into()), StatusCode::Ok);
    brightness
}

#[test]
fn the_options_read_back_what_was_set_and_zero_for_the_pipelines_choice() {
    let mut world = world_with_options();

    enter_world(&mut world, |_| {
        assert_eq!(render_scale(), 0.0);
        assert_eq!(msaa_sample_count(), 0);
        assert_eq!(brightness(), 1.0);

        assert_eq!(acacia_graphics_set_render_scale(0.75), StatusCode::Ok);
        assert_eq!(acacia_graphics_set_msaa_sample_count(4), StatusCode::Ok);
        assert_eq!(acacia_graphics_set_brightness(1.5), StatusCode::Ok);
        assert_eq!(render_scale(), 0.75);
        assert_eq!(msaa_sample_count(), 4);
        assert_eq!(brightness(), 1.5);

        for count in [1, 2, 8] {
            assert_eq!(acacia_graphics_set_msaa_sample_count(count), StatusCode::Ok);
            assert_eq!(msaa_sample_count(), count);
        }
        assert_eq!(acacia_graphics_set_render_scale(0.0), StatusCode::Ok);
        assert_eq!(acacia_graphics_set_msaa_sample_count(0), StatusCode::Ok);
        assert_eq!(render_scale(), 0.0);
        assert_eq!(msaa_sample_count(), 0);
    })
    .expect("no world is bound");

    let graphics = world.resource::<Graphics>();
    assert_eq!(graphics.render_scale(), None);
    assert_eq!(graphics.msaa_sample_count(), None);
    assert_eq!(graphics.brightness(), 1.5);
}

#[test]
fn a_value_the_options_refuse_is_an_invalid_argument_that_changes_nothing() {
    let mut world = world_with_options();

    enter_world(&mut world, |_| {
        assert_eq!(acacia_graphics_set_render_scale(0.5), StatusCode::Ok);
        assert_eq!(acacia_graphics_set_msaa_sample_count(2), StatusCode::Ok);
        assert_eq!(acacia_graphics_set_brightness(0.8), StatusCode::Ok);

        for scale in [-1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                acacia_graphics_set_render_scale(scale),
                StatusCode::InvalidArgument,
                "{scale}"
            );
            assert!(peek_last_error().contains("render scale"), "{scale}");
        }
        for count in [3, 16, u32::MAX] {
            assert_eq!(
                acacia_graphics_set_msaa_sample_count(count),
                StatusCode::InvalidArgument,
                "{count}"
            );
            assert!(peek_last_error().contains("msaa_sample_count"), "{count}");
        }
        for value in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                acacia_graphics_set_brightness(value),
                StatusCode::InvalidArgument,
                "{value}"
            );
            assert!(peek_last_error().contains("brightness"), "{value}");
        }

        assert_eq!(render_scale(), 0.5);
        assert_eq!(msaa_sample_count(), 2);
        assert_eq!(brightness(), 0.8);
    })
    .expect("no world is bound");
}

#[test]
fn the_options_need_the_graphics_resource_and_an_output() {
    let mut world = World::new();

    enter_world(&mut world, |_| {
        let mut scale = 7.0;
        assert_eq!(
            acacia_graphics_get_render_scale((&mut scale).into()),
            StatusCode::InternalError
        );
        assert_eq!(peek_last_error(), MISSING_GRAPHICS);
        assert_eq!(scale, 7.0);
        assert_eq!(acacia_graphics_set_render_scale(0.5), StatusCode::InternalError);
        assert_eq!(acacia_graphics_set_msaa_sample_count(2), StatusCode::InternalError);
        assert_eq!(acacia_graphics_set_brightness(2.0), StatusCode::InternalError);
    })
    .expect("no world is bound");

    let mut world = world_with_options();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_graphics_get_render_scale(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_graphics_get_msaa_sample_count(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_graphics_get_brightness(Out::null()), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn quality_level_reads_sets_rejects_unknown_and_handles_missing_world() {
    use acacia_loader::{BakedQualityLevel, RendererManifest};
    use acacia_render::config::assemble_renderers;

    assert_eq!(acacia_graphics_get_quality_level(), -1);
    assert_eq!(acacia_graphics_set_quality_level(0), StatusCode::InternalError);

    let mut bare = World::new();
    enter_world(&mut bare, |_| {
        assert_eq!(acacia_graphics_get_quality_level(), -1);
        assert_eq!(acacia_graphics_set_quality_level(0), StatusCode::NotReady);
    })
    .expect("no world is bound");

    let manifest = RendererManifest {
        quality_levels: vec![BakedQualityLevel::default(), BakedQualityLevel::default()],
        ..RendererManifest::default()
    };
    let mut world = World::new();
    assemble_renderers(&mut world, &manifest).unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_graphics_get_quality_level(), -1);
        assert_eq!(acacia_graphics_set_quality_level(1), StatusCode::Ok);
        assert_eq!(acacia_graphics_get_quality_level(), 1);
        assert_eq!(acacia_graphics_set_quality_level(-1), StatusCode::Ok);
        assert_eq!(acacia_graphics_get_quality_level(), -1);
        for level in [2, -2, i32::MIN] {
            assert_eq!(acacia_graphics_set_quality_level(level), StatusCode::InvalidArgument);
            assert!(!peek_last_error().is_empty());
        }
        assert_eq!(acacia_graphics_get_quality_level(), -1);
    })
    .expect("no world is bound");
}

#[test]
fn screen_size_reads_resource_defaults_when_absent_and_rejects_null() {
    let mut width = 99;
    let mut height = 88;
    assert_eq!(
        acacia_screen_size_get((&mut width).into(), (&mut height).into()),
        StatusCode::InternalError
    );

    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_screen_size_get(Out::null(), (&mut height).into()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_screen_size_get((&mut width).into(), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_screen_size_get((&mut width).into(), (&mut height).into()),
            StatusCode::Ok
        );
        assert_eq!((width, height), (0, 0));
    })
    .expect("no world is bound");

    world.insert_resource(ScreenSize::new(1920, 1080));
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_screen_size_get((&mut width).into(), (&mut height).into()),
            StatusCode::Ok
        );
        assert_eq!((width, height), (1920, 1080));
    })
    .expect("no world is bound");
}

#[test]
fn ffi_graphics_device_limits_layout_and_offsets_are_fixed() {
    use core::mem::{align_of, offset_of, size_of};

    assert_eq!(size_of::<FfiGraphicsDeviceLimits>(), 120);
    assert_eq!(align_of::<FfiGraphicsDeviceLimits>(), 8);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_uniform_buffer_binding_size), 0);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_storage_buffer_binding_size), 8);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_buffer_size), 16);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_texture_dimension_1d), 24);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_texture_dimension_2d), 28);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_texture_dimension_3d), 32);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_texture_array_layers), 36);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_bind_groups), 40);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_bindings_per_bind_group), 44);
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, max_sampled_textures_per_shader_stage),
        48
    );
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_samplers_per_shader_stage), 52);
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, max_storage_buffers_per_shader_stage),
        56
    );
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, max_storage_textures_per_shader_stage),
        60
    );
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, max_uniform_buffers_per_shader_stage),
        64
    );
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, min_uniform_buffer_offset_alignment),
        68
    );
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, min_storage_buffer_offset_alignment),
        72
    );
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_vertex_buffers), 76);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_vertex_attributes), 80);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_vertex_buffer_array_stride), 84);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_color_attachments), 88);
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, max_compute_workgroup_storage_size),
        92
    );
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_compute_workgroup_size_x), 96);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_compute_workgroup_size_y), 100);
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, max_compute_workgroup_size_z), 104);
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, max_compute_invocations_per_workgroup),
        108
    );
    assert_eq!(
        offset_of!(FfiGraphicsDeviceLimits, max_compute_workgroups_per_dimension),
        112
    );
    assert_eq!(offset_of!(FfiGraphicsDeviceLimits, _pad), 116);
}

#[test]
fn active_msaa_and_device_limits_handle_missing_world_null_and_headless_world() {
    let mut count = 99u32;
    let mut limits = ffi_device_limits(GraphicsDeviceLimits::default());
    assert_eq!(
        acacia_graphics_get_active_msaa_sample_count((&mut count).into()),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_graphics_get_device_limits((&mut limits).into()),
        StatusCode::InternalError
    );

    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_graphics_get_active_msaa_sample_count(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_graphics_get_device_limits(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_graphics_get_active_msaa_sample_count((&mut count).into()),
            StatusCode::Ok
        );
        assert_eq!(count, 0);
        assert_eq!(
            acacia_graphics_get_device_limits((&mut limits).into()),
            StatusCode::NotReady
        );
    })
    .expect("no world is bound");

    let mut graphics = Graphics::default();
    graphics.set_msaa_sample_count(Some(MsaaSampleCount::Eight));
    world.insert_resource(graphics);
    world.insert_resource(RenderTargetSettings {
        sample_count: 4,
        ..RenderTargetSettings::default()
    });
    enter_world(&mut world, |_| {
        assert_eq!(msaa_sample_count(), 8);
        assert_eq!(
            acacia_graphics_get_active_msaa_sample_count((&mut count).into()),
            StatusCode::Ok
        );
        assert_eq!(count, 4);
    })
    .expect("no world is bound");
}
