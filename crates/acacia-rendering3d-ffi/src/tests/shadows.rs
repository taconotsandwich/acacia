use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

fn world_with_options() -> World {
    let mut world = World::new();
    world.insert_resource(Shadows::default());
    world
}

fn read<T: Copy>(get: extern "C" fn(Out<'_, T>) -> StatusCode, mut value: T) -> T {
    assert_eq!(get((&mut value).into()), StatusCode::Ok);
    value
}

#[test]
fn the_options_read_back_what_was_set_and_the_renderers_marker_when_unset() {
    let mut world = world_with_options();

    enter_world(&mut world, |_| {
        assert_eq!(read(acacia_shadows_get_quality, 9), -1);
        assert_eq!(read(acacia_shadows_get_atlas_size, 9), 0);
        assert_eq!(read(acacia_shadows_get_cascade_count, 9), 0);
        assert_eq!(read(acacia_shadows_get_filter, 9), -1);

        for quality in 0..=3 {
            assert_eq!(acacia_shadows_set_quality(quality), StatusCode::Ok);
            assert_eq!(read(acacia_shadows_get_quality, 9), quality);
        }
        for filter in 0..=2 {
            assert_eq!(acacia_shadows_set_filter(filter), StatusCode::Ok);
            assert_eq!(read(acacia_shadows_get_filter, 9), filter);
        }
        assert_eq!(acacia_shadows_set_atlas_size(4096), StatusCode::Ok);
        assert_eq!(acacia_shadows_set_cascade_count(3), StatusCode::Ok);
        assert_eq!(read(acacia_shadows_get_atlas_size, 9), 4096);
        assert_eq!(read(acacia_shadows_get_cascade_count, 9), 3);
    })
    .expect("no world is bound");

    let shadows = *world.resource::<Shadows>();
    assert_eq!(shadows.quality(), Some(ShadowQuality::Ultra));
    assert_eq!(shadows.filter(), Some(ShadowFilter::Pcss));
    assert_eq!(shadows.atlas_size(), Some(4096));
    assert_eq!(shadows.cascade_count(), Some(3));

    enter_world(&mut world, |_| {
        assert_eq!(acacia_shadows_set_quality(-1), StatusCode::Ok);
        assert_eq!(acacia_shadows_set_filter(-1), StatusCode::Ok);
        assert_eq!(acacia_shadows_set_atlas_size(0), StatusCode::Ok);
        assert_eq!(acacia_shadows_set_cascade_count(0), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(*world.resource::<Shadows>(), Shadows::default());
}

#[test]
fn a_value_the_options_refuse_is_an_invalid_argument_that_changes_nothing() {
    let mut world = world_with_options();

    enter_world(&mut world, |_| {
        assert_eq!(acacia_shadows_set_quality(2), StatusCode::Ok);
        assert_eq!(acacia_shadows_set_filter(1), StatusCode::Ok);
        assert_eq!(acacia_shadows_set_cascade_count(2), StatusCode::Ok);

        for quality in [-2, 4, i32::MAX] {
            assert_eq!(
                acacia_shadows_set_quality(quality),
                StatusCode::InvalidArgument,
                "{quality}"
            );
            assert!(peek_last_error().contains("quality"), "{quality}");
        }
        for filter in [-2, 3, i32::MIN] {
            assert_eq!(
                acacia_shadows_set_filter(filter),
                StatusCode::InvalidArgument,
                "{filter}"
            );
            assert!(peek_last_error().contains("filter"), "{filter}");
        }
        for count in [5, u32::MAX] {
            assert_eq!(
                acacia_shadows_set_cascade_count(count),
                StatusCode::InvalidArgument,
                "{count}"
            );
            assert!(peek_last_error().contains("cascade count"), "{count}");
        }

        assert_eq!(read(acacia_shadows_get_quality, 9), 2);
        assert_eq!(read(acacia_shadows_get_filter, 9), 1);
        assert_eq!(read(acacia_shadows_get_cascade_count, 9), 2);
    })
    .expect("no world is bound");
}

#[test]
fn the_options_need_the_shadows_resource_and_an_output() {
    let mut world = World::new();

    enter_world(&mut world, |_| {
        let mut quality = 7;
        assert_eq!(
            acacia_shadows_get_quality((&mut quality).into()),
            StatusCode::InternalError
        );
        assert_eq!(quality, 7);
        assert_eq!(peek_last_error(), MISSING_SHADOWS);
        assert_eq!(acacia_shadows_set_quality(1), StatusCode::InternalError);
        assert_eq!(acacia_shadows_set_atlas_size(1024), StatusCode::InternalError);
        assert_eq!(acacia_shadows_set_cascade_count(2), StatusCode::InternalError);
        assert_eq!(acacia_shadows_set_filter(0), StatusCode::InternalError);
    })
    .expect("no world is bound");

    let mut world = world_with_options();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_shadows_get_quality(Out::null()), StatusCode::InvalidArgument);
        assert_eq!(acacia_shadows_get_atlas_size(Out::null()), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_shadows_get_cascade_count(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_shadows_get_filter(Out::null()), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}
