use acacia_ecs::World;
use acacia_ffi_abi::out_value;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};

use super::*;

fn world_with_filter() -> World {
    let mut world = World::new();
    world.insert_resource(ColorVision::default());
    world
}

fn deficiency() -> (StatusCode, i32) {
    out_value(|out| acacia_color_vision_get_deficiency(out))
}

fn mode() -> (StatusCode, i32) {
    out_value(|out| acacia_color_vision_get_mode(out))
}

fn strength() -> (StatusCode, f32) {
    out_value(|out| acacia_color_vision_get_strength(out))
}

#[test]
fn each_option_reads_back_what_was_set_and_minus_one_for_the_pipelines_choice() {
    let mut world = world_with_filter();
    enter_world(&mut world, |_| {
        assert_eq!(deficiency(), (StatusCode::Ok, -1));
        assert_eq!(mode(), (StatusCode::Ok, -1));
        assert_eq!(strength(), (StatusCode::Ok, -1.0));

        assert_eq!(acacia_color_vision_set_deficiency(2), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_mode(2), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_strength(0.25), StatusCode::Ok);
        assert_eq!(deficiency(), (StatusCode::Ok, 2));
        assert_eq!(mode(), (StatusCode::Ok, 2));
        assert_eq!(strength(), (StatusCode::Ok, 0.25));

        for index in [0, 1] {
            assert_eq!(acacia_color_vision_set_deficiency(index), StatusCode::Ok);
            assert_eq!(acacia_color_vision_set_mode(index), StatusCode::Ok);
            assert_eq!(deficiency(), (StatusCode::Ok, index));
            assert_eq!(mode(), (StatusCode::Ok, index));
        }
        for bound in [0.0, 1.0] {
            assert_eq!(acacia_color_vision_set_strength(bound), StatusCode::Ok);
            assert_eq!(strength(), (StatusCode::Ok, bound));
        }
    })
    .expect("no world is bound");
    let vision = *world.resource::<ColorVision>();
    assert_eq!(vision.deficiency(), Some(ColorVisionDeficiency::Deuteranopia));
    assert_eq!(vision.mode(), Some(ColorVisionMode::Simulate));
    assert_eq!(vision.strength(), Some(1.0));

    enter_world(&mut world, |_| {
        assert_eq!(acacia_color_vision_set_deficiency(-1), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_mode(-1), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_strength(-1.0), StatusCode::Ok);
        assert_eq!(deficiency(), (StatusCode::Ok, -1));
        assert_eq!(mode(), (StatusCode::Ok, -1));
        assert_eq!(strength(), (StatusCode::Ok, -1.0));
    })
    .expect("no world is bound");
    assert_eq!(*world.resource::<ColorVision>(), ColorVision::default());
}

#[test]
fn a_value_the_filter_refuses_is_an_invalid_argument_that_changes_nothing() {
    let mut world = world_with_filter();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_color_vision_set_deficiency(1), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_mode(1), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_strength(0.5), StatusCode::Ok);
        for invalid in [3, -2, i32::MIN, i32::MAX] {
            assert_eq!(acacia_color_vision_set_deficiency(invalid), StatusCode::InvalidArgument);
            assert_eq!(
                peek_last_error(),
                format!("deficiency must be from 0 to 2, or -1 for the render pipeline's, found {invalid}")
            );
            assert_eq!(acacia_color_vision_set_mode(invalid), StatusCode::InvalidArgument);
            assert_eq!(
                peek_last_error(),
                format!("mode must be from 0 to 2, or -1 for the render pipeline's, found {invalid}")
            );
        }
        for invalid in [1.5, -0.5, -1.25, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                acacia_color_vision_set_strength(invalid),
                StatusCode::InvalidArgument,
                "{invalid}"
            );
            assert_eq!(
                peek_last_error(),
                format!("color vision strength must be from 0 to 1, found {invalid}")
            );
        }
        assert_eq!(deficiency(), (StatusCode::Ok, 1));
        assert_eq!(mode(), (StatusCode::Ok, 1));
        assert_eq!(strength(), (StatusCode::Ok, 0.5));
    })
    .expect("no world is bound");
}

#[test]
fn a_world_without_the_filter_reports_it_missing() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(deficiency().0, StatusCode::InternalError);
        assert_eq!(peek_last_error(), MISSING_COLOR_VISION);
        assert_eq!(mode().0, StatusCode::InternalError);
        assert_eq!(strength().0, StatusCode::InternalError);
        assert_eq!(acacia_color_vision_set_deficiency(0), StatusCode::InternalError);
        assert_eq!(acacia_color_vision_set_mode(0), StatusCode::InternalError);
        assert_eq!(acacia_color_vision_set_strength(0.5), StatusCode::InternalError);
    })
    .expect("no world is bound");
}

#[test]
fn a_script_sees_its_own_writes_before_they_reach_the_world() {
    let mut world = world_with_filter();
    enter_world(&mut world, |_| {
        begin_script_overlay();
        enter_deferred();
        assert_eq!(acacia_color_vision_set_deficiency(2), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_mode(2), StatusCode::Ok);
        assert_eq!(acacia_color_vision_set_strength(0.75), StatusCode::Ok);
        assert_eq!(deficiency(), (StatusCode::Ok, 2));
        assert_eq!(mode(), (StatusCode::Ok, 2));
        assert_eq!(strength(), (StatusCode::Ok, 0.75));
        assert_eq!(acacia_color_vision_set_mode(5), StatusCode::InvalidArgument);
        assert_eq!(acacia_color_vision_set_strength(2.0), StatusCode::InvalidArgument);
        assert_eq!(mode(), (StatusCode::Ok, 2));
        assert_eq!(strength(), (StatusCode::Ok, 0.75));
    })
    .expect("no world is bound");
    assert_eq!(*world.resource::<ColorVision>(), ColorVision::default());
    exit_deferred();
    end_script_overlay();
    flush_core_commands(&mut world);
    let vision = *world.resource::<ColorVision>();
    assert_eq!(vision.deficiency(), Some(ColorVisionDeficiency::Tritanopia));
    assert_eq!(vision.mode(), Some(ColorVisionMode::Correct));
    assert_eq!(vision.strength(), Some(0.75));
}

#[test]
fn a_null_output_is_an_invalid_argument() {
    let mut world = world_with_filter();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_color_vision_get_deficiency(Out::null()),
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().starts_with("out: "));
        assert_eq!(acacia_color_vision_get_mode(Out::null()), StatusCode::InvalidArgument);
        assert!(peek_last_error().starts_with("out: "));
        assert_eq!(
            acacia_color_vision_get_strength(Out::null()),
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().starts_with("out: "));
    })
    .expect("no world is bound");
}
